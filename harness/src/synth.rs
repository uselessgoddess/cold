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

use crate::config::{Config, Core, Variant};
use crate::sw::pretty;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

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
        if self.est_freq_mhz > 0.0 {
            1000.0 / self.est_freq_mhz
        } else {
            0.0
        }
    }
}

pub fn out_path(root: &Path, core: &str, variant: &str) -> PathBuf {
    root.join("build/synth").join(core).join(variant).join("synth.json")
}

/// A liberty file, if someone fetched one. Optional on purpose: the harness
/// has to produce an area number on a machine with nothing but yosys.
pub fn liberty(root: &Path) -> Option<PathBuf> {
    let dir = root.join("synth/lib");
    let mut libs: Vec<PathBuf> = std::fs::read_dir(&dir)
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().map(|x| x == "lib").unwrap_or(false))
        .collect();
    libs.sort();
    libs.into_iter().next()
}

fn stale(json: &Path, sources: &[PathBuf], root: &Path) -> bool {
    let Ok(t) = json.metadata().and_then(|m| m.modified()) else { return true };
    let mut inputs: Vec<PathBuf> = sources.to_vec();
    inputs.push(root.join("cores.toml"));
    inputs.push(root.join("rtl/cold_defs.svh"));
    inputs.iter().any(|p| match p.metadata().and_then(|m| m.modified()) {
        Ok(s) => s > t,
        Err(_) => true,
    })
}

pub fn synth(
    yosys: &str,
    root: &Path,
    cfg: &Config,
    core: &Core,
    variant: &Variant,
    force: bool,
    verbose: bool,
) -> Result<SynthResult, String> {
    let json = out_path(root, &core.name, &variant.name);
    let sources = core.sources(root).map_err(|e| format!("{}: {e}", core.dir))?;
    let lib = liberty(root);
    let lib_name: Option<String> =
        lib.as_ref().map(|l| l.file_name().unwrap_or_default().to_string_lossy().into());
    if !force && !stale(&json, &sources, root) {
        if let Ok(text) = std::fs::read_to_string(&json) {
            if let Ok(r) = serde_json::from_str::<SynthResult>(&text) {
                // Adding or removing a library changes the answer, and neither
                // touches a source file, so mtimes alone would not notice.
                if r.library == lib_name {
                    return Ok(r);
                }
            }
        }
    }

    let dir = json.parent().unwrap().to_path_buf();
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;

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
    }

    let script_path = dir.join("synth.ys");
    std::fs::write(&script_path, &script).map_err(|e| format!("{}: {e}", script_path.display()))?;

    let mut cmd = Command::new(yosys);
    cmd.current_dir(root).arg("-s").arg(&script_path);
    if verbose {
        eprintln!("+ {}", pretty(&cmd));
    }
    let out = cmd.output().map_err(|e| format!("{yosys}: {e}"))?;
    let log =
        format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    let log_path = dir.join("yosys.log");
    let _ = std::fs::write(&log_path, &log);
    if !out.status.success() {
        return Err(format!(
            "yosys failed for {}/{}; see {}",
            core.name,
            variant.name,
            log_path.display()
        ));
    }

    let mut result = parse(&log, cfg, &core.name, &variant.name, lib_name)?;
    result.est_freq_mhz = if result.depth > 0 && cfg.synth.ns_per_level > 0.0 {
        1000.0 / (result.depth as f64 * cfg.synth.ns_per_level)
    } else {
        0.0
    };

    let text = serde_json::to_string_pretty(&result).map_err(|e| e.to_string())?;
    std::fs::write(&json, text).map_err(|e| format!("{}: {e}", json.display()))?;
    Ok(result)
}

/// One `stat` block: how many cells of each type, and what the library says
/// they cost if it was asked.
struct Stat {
    cells: u64,
    counts: BTreeMap<String, u64>,
    chip_area: Option<f64>,
}

/// A stat line is `<count> <name>`, or `<count> <area> <name>` when yosys was
/// given a liberty file (`8  -  $scopeinfo`, `358  380.912  AND2_X1`). The
/// per-cell-type lines follow the `cells` line and stop at the first line that
/// is not one, which is how a library cell named like prose stays out.
fn read_stat(block: &str) -> Stat {
    let mut st = Stat { cells: 0, counts: BTreeMap::new(), chip_area: None };
    let mut in_cells = false;
    for line in block.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("Chip area for module '\\cold_top':") {
            st.chip_area = rest.trim().parse::<f64>().ok();
        }
        let fields: Vec<&str> = t.split_whitespace().collect();
        let counted = match fields.as_slice() {
            [n, name] => n.parse::<u64>().ok().map(|n| (n, *name)),
            // the middle field is the area, `-` for a cell the library does not
            // price; anything else in that position means this is not a cell line
            [n, area, name] if area.parse::<f64>().is_ok() || *area == "-" => {
                n.parse::<u64>().ok().map(|n| (n, *name))
            }
            _ => None,
        };
        match counted {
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
) -> Result<SynthResult, String> {
    let blocks: Vec<usize> = log.match_indices("=== cold_top ===").map(|(i, _)| i).collect();
    if blocks.is_empty() {
        return Err("yosys produced no statistics for cold_top; see the log".to_string());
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
        return Err(
            "synth/lib holds a liberty file but yosys reported no chip area; see the log".into()
        );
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
