//! `cold synth`: what the design costs in gates, and how fast it could run.
//!
//! yosys maps the RTL to gates for real, so the cell count and the flop count
//! are measurements. The critical path is not: yosys has no timing engine, so
//! the harness uses the longest topological path through the mapped netlist as
//! a proxy for logic depth and multiplies it by a per-level delay from
//! cores.toml. That proxy is pessimistic -- it counts false paths -- and it is
//! the same kind of pessimistic for every variant, which is what makes the
//! comparison between two rows meaningful even when the absolute megahertz is
//! not.
//!
//! Drop a liberty file in `synth/lib` (see `synth/fetch-liberty.sh`) and the
//! area becomes the library's own, in square microns; without one it is a sum
//! of gate equivalents from cores.toml. Depth is measured the same way either
//! way, so the two setups disagree about area and agree about frequency.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::config::{Config, Core, Variant};
use crate::{Error, Result, cmd, fs};

/// The gate set abc maps to. A richer set than plain NAND/NOR is closer to
/// what a real standard cell library offers, and stops a 32-bit multiplier
/// from looking twice as deep as it is.
const GATES: &str = "AND,NAND,OR,NOR,XOR,XNOR,ANDNOT,ORNOT,MUX,NMUX,AOI3,OAI3,AOI4,OAI4";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SynthResult {
    pub core: String,
    pub variant: String,
    /// Total mapped cells, flip-flops included. Library cells when a liberty
    /// file was used, yosys's own gates otherwise.
    pub cells: u64,
    pub flops: u64,
    /// Area in NAND2 equivalents, from the table in cores.toml. Always present,
    /// because the energy model and every ratio in `cold compare` are stated in
    /// it and must not change units depending on what is in synth/lib.
    pub area_ge: f64,
    /// Square microns, when a liberty file priced the design for real.
    pub area_um2: Option<f64>,
    /// File name of the library that produced `area_um2`.
    pub library: Option<String>,
    /// Longest topological path through the mapped netlist, in gate levels.
    pub depth: u64,
    pub est_freq_mhz: f64,
    pub cell_counts: BTreeMap<String, u64>,
    /// Cells the gate-equivalent table did not name, so a stale table is
    /// visible instead of silently producing a wrong area.
    pub unknown_cells: Vec<String>,
}

impl SynthResult {
    pub fn area_kge(&self) -> f64 {
        self.area_ge / 1000.0
    }
    pub fn ns_per_cycle(&self) -> f64 {
        if self.est_freq_mhz > 0.0 { 1000.0 / self.est_freq_mhz } else { 0.0 }
    }
}

pub fn out_path(root: &Path, core: &str, variant: &str) -> PathBuf {
    root.join("build/synth").join(core).join(variant).join("synth.json")
}

/// The library-mapped netlist, written whenever there was a library to map to.
/// `cold place` reads it, and nothing else does -- it is the one artefact of
/// synthesis that is a design rather than a number.
pub fn netlist_path(root: &Path, core: &str, variant: &str) -> PathBuf {
    root.join("build/synth").join(core).join(variant).join("netlist.v")
}

/// A liberty file, if someone fetched one. Optional on purpose: the harness
/// has to produce an area number on a machine with nothing but yosys.
pub fn liberty(root: &Path) -> Option<PathBuf> {
    // Sorted, so two machines holding the same two files pick the same one.
    let libs = fs::entries(&root.join("synth/lib")).ok()?;
    libs.into_iter().find(|p| p.extension().is_some_and(|x| x == "lib"))
}

pub fn synth(
    yosys: &str,
    root: &Path,
    cfg: &Config,
    core: &Core,
    variant: &Variant,
    force: bool,
    verbose: bool,
) -> Result<SynthResult> {
    let json = out_path(root, &core.name, &variant.name);
    let sources = core.sources(root)?;
    let lib = liberty(root);
    let lib_name: Option<String> =
        lib.as_ref().map(|l| l.file_name().unwrap_or_default().to_string_lossy().into());
    let inputs =
        sources.iter().cloned().chain([root.join("cores.toml"), root.join("rtl/cold_defs.svh")]);
    // A netlist that is not there is a reason to run again, even when every
    // number is cached: it is what `cold place` needs, and it costs a yosys run
    // to get back.
    let netlist = netlist_path(root, &core.name, &variant.name);
    let have_netlist = lib.is_none() || netlist.exists();
    if !force && have_netlist && !fs::stale(&json, inputs) {
        // Adding or removing a library changes the answer, and neither touches
        // a source file, so mtimes alone would not notice.
        match fs::read_json::<SynthResult>(&json) {
            Ok(cached) if cached.library == lib_name => return Ok(cached),
            _ => {}
        }
    }

    let dir = json.parent().unwrap().to_path_buf();
    fs::create_dir(&dir)?;

    let mut script = String::new();
    script.push_str(&format!(
        "read_verilog -sv -I{} {}\n",
        root.join("rtl").display(),
        sources.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(" ")
    ));
    // chparam must run before the first hierarchy pass, which prunes the
    // modules a parameterised instance would have needed.
    if !variant.params.is_empty() {
        let sets: Vec<String> =
            variant.params.iter().map(|(k, v)| format!("-set {k} {v}")).collect();
        script.push_str(&format!("chparam {} cold_top\n", sets.join(" ")));
    }
    script.push_str("hierarchy -check -top cold_top\n");
    script.push_str("synth -top cold_top -flatten\n");
    // Depth always comes from the generic gate set, liberty file or not. `ltp`
    // has no way to tell that a `DFFR_X1` is a flop, so on a library-mapped
    // netlist `-noff` excludes nothing and the "longest path" runs through
    // registers; on the generic one the flops are `$_DFF_*` and it stops at
    // them. Doing it this way also keeps depth -- and so the frequency estimate
    // -- comparable between a machine that has a library and one that does not.
    script.push_str(&format!("abc -g {GATES}\nopt_clean\nstat\nltp -noff\n"));
    // The second abc run re-maps the same logic to real cells; it is the slow
    // one, and it only adds the square microns. Everything else is already
    // known by the time it starts.
    if let Some(l) = &lib {
        script.push_str(&format!(
            "dfflibmap -liberty {lib}\nabc -liberty {lib}\nopt_clean\nstat -liberty {lib}\n",
            lib = l.display()
        ));
        // The netlist `cold place` reads. `-noattr` and friends keep it to the
        // Verilog subset OpenROAD's reader accepts; without them yosys writes
        // attributes and expressions it is happy to read back and nothing else
        // is.
        script.push_str(&format!(
            "write_verilog -noattr -noexpr -nohex -nodec {}\n",
            netlist.display()
        ));
    }

    let script_path = dir.join("synth.ys");
    fs::write(&script_path, &script)?;

    let mut cmd = Command::new(yosys);
    cmd.current_dir(root).arg("-s").arg(&script_path);
    let out = cmd::output(&mut cmd, verbose)?;
    // The log is what a failure points at, so it is written either way.
    let log =
        format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    let log_path = dir.join("yosys.log");
    fs::write(&log_path, &log)?;
    if !out.status.success() {
        let (core, variant) = (core.name.clone(), variant.name.clone());
        return Err(Error::Yosys { core, variant, log: log_path });
    }

    let mut result = parse(&log, cfg, &core.name, &variant.name, lib_name)?;
    result.est_freq_mhz = est_freq_mhz(result.depth, cfg.synth.ns_per_level);
    fs::write_json(&json, &result)?;
    Ok(result)
}

/// The frequency model, in one place because it is the number people quote and
/// the one that is not measured. Depth is gate levels; `ns_per_level` is from
/// cores.toml. A design with no depth -- yosys never reached `ltp` -- gets zero,
/// which every table prints as `-` rather than as a suspiciously round number.
fn est_freq_mhz(depth: u64, ns_per_level: f64) -> f64 {
    if depth > 0 && ns_per_level > 0.0 { 1000.0 / (depth as f64 * ns_per_level) } else { 0.0 }
}

/// One `stat` block: how many cells of each type, and what the library says
/// they cost if it was asked.
struct Stat {
    cells: u64,
    counts: BTreeMap<String, u64>,
    chip_area: Option<f64>,
}

/// One line of a `stat` block, as a count and the thing counted -- where the
/// total reads as the cell type `cells`, because that is how yosys writes it.
///
/// The two yosys layouts disagree about the order. Up to 0.35 -- Ubuntu 24.04
/// still ships 0.33 -- the list is `$_AND_  229` under a `Number of cells:`
/// heading; from 0.36 it is a table, `229  -  $_AND_`, whose middle column is
/// what the library charges for the cell (`-` where it prices nothing). A cell
/// type is never a bare number, so whichever field is one is the count.
fn cell_line<'a>(fields: &[&'a str]) -> Option<(u64, &'a str)> {
    match *fields {
        ["Number", "of", "cells:", n] => Some((n.parse().ok()?, "cells")),
        [a, b] => match (a.parse::<u64>(), b.parse::<u64>()) {
            (Ok(n), Err(_)) => Some((n, b)),
            (Err(_), Ok(n)) => Some((n, a)),
            _ => None,
        },
        // anything else in the middle position means this is not a cell line
        [n, area, name] if area.parse::<f64>().is_ok() || area == "-" => {
            Some((n.parse().ok()?, name))
        }
        _ => None,
    }
}

/// The per-cell-type lines follow the `cells` line and stop at the first line
/// that is not one, which is how a library cell named like prose stays out.
fn read_stat(block: &str) -> Stat {
    let mut st = Stat { cells: 0, counts: BTreeMap::new(), chip_area: None };
    let mut in_cells = false;
    for line in block.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("Chip area for module '\\cold_top':") {
            st.chip_area = rest.trim().parse::<f64>().ok();
        }
        let fields: Vec<&str> = t.split_whitespace().collect();
        match cell_line(&fields) {
            Some((n, "cells")) => {
                st.cells = n;
                in_cells = true;
            }
            Some((n, name)) if in_cells => {
                st.counts.insert(name.to_string(), n);
            }
            // blank lines inside the block are yosys's own formatting
            _ if t.is_empty() => {}
            _ => in_cells = false,
        }
    }
    st
}

fn parse(
    log: &str,
    cfg: &Config,
    core: &str,
    variant: &str,
    library: Option<String>,
) -> Result<SynthResult> {
    let blocks: Vec<usize> = log.match_indices("=== cold_top ===").map(|(i, _)| i).collect();
    if blocks.is_empty() {
        return Err(Error::NoStatistics);
    }
    // The generic mapping is the last block before `ltp` ran -- earlier ones
    // belong to `synth`'s own progress reports. The library mapping, when there
    // is one, is everything after it.
    let ltp_at = log.rfind("Longest topological path in").unwrap_or(log.len());
    let generic_at = *blocks.iter().rev().find(|&&i| i < ltp_at).unwrap_or(&blocks[0]);
    let generic = read_stat(&log[generic_at..ltp_at.max(generic_at)]);
    let mapped = blocks.iter().rev().find(|&&i| i > ltp_at).map(|&i| read_stat(&log[i..]));

    // `ltp_at == log.len()` when yosys never got that far, and an empty slice
    // has no first line, so a missing ltp reads as depth zero rather than panics
    let depth = log[ltp_at..]
        .lines()
        .next()
        .and_then(|l| l.split("length=").nth(1))
        .and_then(|s| s.trim_end_matches("):").trim_end_matches(')').parse::<u64>().ok())
        .unwrap_or(0);

    // Gate equivalents always come from the generic gates, whose names the
    // cores.toml table knows; a library cell is priced by the library instead.
    let mut area_ge = 0.0;
    let mut unknown_cells = Vec::new();
    for (name, n) in &generic.counts {
        if name == "$scopeinfo" {
            continue;
        }
        match cfg.synth.gate_equivalents.get(name) {
            Some(ge) => area_ge += ge * *n as f64,
            None => {
                area_ge += default_ge(name) * *n as f64;
                unknown_cells.push(name.clone());
            }
        }
    }

    // Cell and flop counts describe whatever the design ended up made of, so
    // they follow the library when there is one.
    let counted = mapped.as_ref().unwrap_or(&generic);
    let flops = counted.counts.iter().filter(|(n, _)| is_flop(n)).map(|(_, c)| *c).sum::<u64>();
    let area_um2 = mapped.as_ref().and_then(|m| m.chip_area);
    if library.is_some() && area_um2.is_none() {
        return Err(Error::NoChipArea);
    }

    Ok(SynthResult {
        core: core.to_string(),
        variant: variant.to_string(),
        cells: counted.cells,
        flops,
        area_ge,
        area_um2,
        library,
        depth,
        est_freq_mhz: 0.0,
        cell_counts: counted.counts.clone(),
        unknown_cells,
    })
}

/// Recognises yosys's own gate names (`$_DFF_P_`, `$_SDFFCE_PN0P_`), nangate
/// style names (`DFFR_X1`) and sky130 style ones (`sky130_fd_sc_hd__dfxtp_1`,
/// `..__sdfrtp_1`, `..__edfxtp_1`). A heuristic, and it only feeds the flop
/// column -- area comes from the library, never from this.
fn is_flop(name: &str) -> bool {
    let n = name.to_ascii_uppercase();
    ["DFF", "LATCH", "__DF", "__SDF", "__EDF"].iter().any(|k| n.contains(k))
}

/// What a cell costs when cores.toml does not name it. Classified by yosys's
/// own naming scheme so a new gate type is approximated rather than ignored.
fn default_ge(name: &str) -> f64 {
    if is_flop(name) {
        // a plain flop is ~5 GE; every extra input (enable, set, reset) adds one
        let extras = name.matches(['E', 'C']).count() as f64;
        5.0 + extras.min(3.0)
    } else if name.contains("XOR") || name.contains("XNOR") {
        2.67
    } else if name.contains("MUX") {
        2.33
    } else if name.contains("AOI") || name.contains("OAI") {
        1.83
    } else if name.contains("NOT") {
        0.67
    } else {
        1.33
    }
}

// ---------------------------------------------------------------------------
// Tests
//
// Every number `cold synth` prints is read out of a yosys log by the two
// functions above, so the fixtures here are trimmed from a real one -- the same
// header lines, the same `-` for an unpriced cell, the same scientific notation
// in the area column. What is being checked is that a log shaped like yosys's
// produces the numbers the tables claim, and that a log that stopped early
// produces an error rather than a plausible zero.
// ---------------------------------------------------------------------------
#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::Tree;

    /// A cores.toml with three gates priced and the rest left to the fallback.
    fn cfg() -> Config {
        toml::from_str(
            r#"
            [synth]
            ns_per_level = 0.030
            [synth.gate_equivalents]
            "$_AND_" = 1.5
            "$_XOR_" = 3.0
            "$_DFF_P_" = 5.0
            "#,
        )
        .unwrap()
    }

    /// yosys's own progress stat, long before the mapping that counts.
    const EARLY: &str = "\
=== cold_top ===

     999 cells
     999   $_AND_
";

    /// The generic gate mapping: `abc -g`, then `stat`.
    const GENERIC: &str = "\
=== cold_top ===

        +----------Local Count, excluding submodules.
        | 
    1200 wires
      17 cells
        4   $_AND_
        2   $_XOR_
        8   $_DFF_P_
        2   $_MUX_
        1   $scopeinfo
";

    const LTP: &str = "\
15. Executing LTP pass (find longest path).

Longest topological path in cold_top (length=91):
    0: \\u_core.ex_insn [19]
    1: $abc$70696$new_n3672 (via $abc$70696$auto$blifparse.cc:397:parse_blif$70844)
";

    /// The library mapping: `abc -liberty`, then `stat -liberty`.
    const MAPPED: &str = "\
=== cold_top ===

        +----------Local Count, excluding submodules.
        |        +-Local Area, excluding submodules.
        |        | 
   22000        - wires
      20 3.2E+03 cells
       1        -   $scopeinfo
       6    6.384   DFFR_X1
      10 1.06E+03   AND2_X1
       3     4.200   XOR2_X1

   Area for cell type $scopeinfo is unknown!
   Chip area for module '\\cold_top': 3212.068000
";

    /// The same two blocks as yosys 0.33 writes them: a heading instead of a
    /// table, the count on the right, and no area column at all -- the library
    /// speaks only through `Chip area`. Ubuntu 24.04 ships this yosys, so this
    /// is what CI reads.
    const GENERIC_OLD: &str = "\
=== cold_top ===

   Number of wires:               1200
   Number of processes:              0
   Number of cells:                 17
     $_AND_                          4
     $_XOR_                          2
     $_DFF_P_                        8
     $_MUX_                          2
     $scopeinfo                      1
";

    const MAPPED_OLD: &str = "\
=== cold_top ===

   Number of wires:              22000
   Number of cells:                 20
     $scopeinfo                      1
     AND2_X1                        10
     DFFR_X1                         6
     XOR2_X1                         3

   Area for cell type $scopeinfo is unknown!
   Chip area for module '\\cold_top': 3212.068000
";

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    #[test]
    fn read_stat_counts_generic_gates() {
        let st = read_stat(GENERIC);
        assert_eq!(st.cells, 17);
        assert_eq!(st.counts.get("$_AND_"), Some(&4));
        assert_eq!(st.counts.get("$_DFF_P_"), Some(&8));
        // `1200 wires` comes before the cells line and is not a cell
        assert_eq!(st.counts.get("wires"), None);
        assert_eq!(st.chip_area, None);
    }

    #[test]
    fn read_stat_reads_the_library_area() {
        let st = read_stat(MAPPED);
        assert_eq!(st.cells, 20);
        assert_eq!(st.counts.get("DFFR_X1"), Some(&6));
        // the middle column is an area, and `-` where the library has no price
        assert_eq!(st.counts.get("$scopeinfo"), Some(&1));
        assert!(close(st.chip_area.unwrap(), 3212.068));
    }

    /// The cell list ends at the first line that is not a cell line. Without
    /// that rule a library whose cells are named like prose would be counted.
    #[test]
    fn read_stat_stops_at_the_first_line_that_is_not_a_cell() {
        let st = read_stat(
            "\
      10 cells
       4   $_AND_
   Area for cell type $scopeinfo is unknown!
       7   NotACell
",
        );
        assert_eq!(st.counts.get("$_AND_"), Some(&4));
        assert_eq!(st.counts.get("NotACell"), None);
    }

    #[test]
    fn parse_takes_the_last_generic_block_before_ltp() -> Result<()> {
        let log = format!("{EARLY}{GENERIC}{LTP}{MAPPED}");
        let r = parse(&log, &cfg(), "frost", "base", Some("nangate.lib".into()))?;

        assert_eq!(r.depth, 91);
        // 4*1.5 + 2*3.0 + 8*5.0 from the table, 2*2.33 for the unpriced $_MUX_.
        // The 999 gates in the progress block are not in it, which is the point.
        assert!(close(r.area_ge, 6.0 + 6.0 + 40.0 + 4.66), "area_ge was {}", r.area_ge);
        assert_eq!(r.unknown_cells, vec!["$_MUX_".to_string()]);
        // what the design is made of follows the library when there is one
        assert_eq!(r.cells, 20);
        assert_eq!(r.flops, 6);
        assert!(close(r.area_um2.unwrap(), 3212.068));
        assert_eq!(r.library.as_deref(), Some("nangate.lib"));
        Ok(())
    }

    /// The same log from an older yosys has to produce the same numbers, or the
    /// area column is a zero on every machine that installed yosys from its
    /// distribution rather than building it.
    #[test]
    fn parse_reads_the_older_yosys_layout_too() -> Result<()> {
        let log = format!("{GENERIC_OLD}{LTP}{MAPPED_OLD}");
        let r = parse(&log, &cfg(), "frost", "base", Some("nangate.lib".into()))?;

        assert!(close(r.area_ge, 6.0 + 6.0 + 40.0 + 4.66), "area_ge was {}", r.area_ge);
        assert_eq!(r.unknown_cells, vec!["$_MUX_".to_string()]);
        assert_eq!(r.cells, 20);
        assert_eq!(r.flops, 6);
        assert!(close(r.area_um2.unwrap(), 3212.068));
        assert_eq!(r.depth, 91);
        Ok(())
    }

    #[test]
    fn parse_without_a_library_counts_the_generic_gates() -> Result<()> {
        let log = format!("{EARLY}{GENERIC}{LTP}");
        let r = parse(&log, &cfg(), "frost", "base", None)?;
        assert_eq!(r.cells, 17);
        assert_eq!(r.flops, 8);
        assert_eq!(r.area_um2, None);
        assert_eq!(r.depth, 91);
        Ok(())
    }

    #[test]
    fn parse_refuses_a_log_with_no_statistics() {
        let err = parse("yosys said nothing useful\n", &cfg(), "frost", "base", None)
            .expect_err("no cold_top block is an error");
        assert!(matches!(err, Error::NoStatistics), "{err}");
    }

    /// A liberty file that produced no chip area means the mapping did not
    /// happen; reporting the generic numbers under a library's name would be a
    /// quiet lie about what was measured.
    #[test]
    fn parse_refuses_a_library_that_priced_nothing() {
        let log = format!("{GENERIC}{LTP}");
        let err = parse(&log, &cfg(), "frost", "base", Some("nangate.lib".into()))
            .expect_err("a library with no area is an error");
        assert!(matches!(err, Error::NoChipArea), "{err}");
    }

    /// yosys can die between `stat` and `ltp`. Depth zero prints as `-`.
    #[test]
    fn parse_survives_a_log_that_never_reached_ltp() -> Result<()> {
        let r = parse(GENERIC, &cfg(), "frost", "base", None)?;
        assert_eq!(r.depth, 0);
        assert!(close(est_freq_mhz(r.depth, 0.030), 0.0));
        Ok(())
    }

    #[test]
    fn frequency_follows_depth() {
        // 91 levels at 30ps each is 2.73ns, which is 366MHz
        assert!(close(est_freq_mhz(91, 0.030), 1000.0 / 2.73));
        // half the depth is twice the frequency, which is the whole model
        assert!(close(est_freq_mhz(46, 0.030) / est_freq_mhz(92, 0.030), 2.0));
        assert_eq!(est_freq_mhz(0, 0.030), 0.0);
        assert_eq!(est_freq_mhz(91, 0.0), 0.0);
    }

    #[test]
    fn flops_are_recognised_in_three_naming_schemes() {
        for name in ["$_DFF_P_", "$_SDFFCE_PN0P_", "DFFR_X1", "sky130_fd_sc_hd__dfxtp_1"] {
            assert!(is_flop(name), "{name} is a flop");
        }
        for name in ["$_AND_", "MUX2_X1", "NAND2_X1"] {
            assert!(!is_flop(name), "{name} is not a flop");
        }
    }

    #[test]
    fn unpriced_cells_are_approximated_by_kind() {
        assert!(close(default_ge("$_XOR_"), 2.67));
        assert!(close(default_ge("$_MUX_"), 2.33));
        assert!(close(default_ge("$_AOI3_"), 1.83));
        assert!(close(default_ge("$_NOT_"), 0.67));
        assert!(close(default_ge("$_AND_"), 1.33));
        // a plain flop, then one with an enable
        assert!(close(default_ge("$_DFF_P_"), 5.0));
        assert!(close(default_ge("$_DFFE_PP_"), 6.0));
    }

    #[test]
    fn liberty_picks_one_file_and_tolerates_none() {
        let t = Tree::new();
        assert_eq!(liberty(t.path()), None, "no synth/lib at all");
        t.dir("synth/lib");
        assert_eq!(liberty(t.path()), None, "an empty synth/lib");
        t.write("synth/lib/README.md", "put a .lib here\n");
        assert_eq!(liberty(t.path()), None, "only a readme");
        t.write("synth/lib/zzz.lib", "");
        t.write("synth/lib/aaa.lib", "");
        // sorted, so two machines with the same two files agree
        assert_eq!(liberty(t.path()), Some(t.path().join("synth/lib/aaa.lib")));
    }
}
