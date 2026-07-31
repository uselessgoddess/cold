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
    /// Total mapped cells, flip-flops included.
    pub cells: u64,
    pub flops: u64,
    /// Area in NAND2 equivalents, or in library units when a liberty file was
    /// used (`area_source` says which).
    pub area_ge: f64,
    pub area_source: String,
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
fn liberty(root: &Path) -> Option<PathBuf> {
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
    if !force && !stale(&json, &sources, root) {
        if let Ok(text) = std::fs::read_to_string(&json) {
            if let Ok(r) = serde_json::from_str::<SynthResult>(&text) {
                return Ok(r);
            }
        }
    }

    let dir = json.parent().unwrap().to_path_buf();
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;

    let lib = liberty(root);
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
    match &lib {
        Some(l) => script.push_str(&format!(
            "dfflibmap -liberty {lib}\nabc -liberty {lib}\nopt_clean\nstat -liberty {lib}\n",
            lib = l.display()
        )),
        None => script.push_str(&format!("abc -g {GATES}\nopt_clean\nstat\n")),
    }
    script.push_str("ltp -noff\n");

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

    let mut result = parse(&log, cfg, &core.name, &variant.name, lib.is_some())?;
    result.est_freq_mhz = if result.depth > 0 && cfg.synth.ns_per_level > 0.0 {
        1000.0 / (result.depth as f64 * cfg.synth.ns_per_level)
    } else {
        0.0
    };

    let text = serde_json::to_string_pretty(&result).map_err(|e| e.to_string())?;
    std::fs::write(&json, text).map_err(|e| format!("{}: {e}", json.display()))?;
    Ok(result)
}

fn parse(
    log: &str,
    cfg: &Config,
    core: &str,
    variant: &str,
    used_liberty: bool,
) -> Result<SynthResult, String> {
    // The last `stat` block is the one for cold_top after mapping.
    let stat_start = log
        .rfind("=== cold_top ===")
        .ok_or_else(|| "yosys produced no statistics for cold_top; see the log".to_string())?;
    let stat = &log[stat_start..];

    let mut cell_counts = BTreeMap::new();
    let mut cells = 0u64;
    let mut chip_area = None;
    for line in stat.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("Chip area for module '\\cold_top':") {
            chip_area = rest.trim().parse::<f64>().ok();
        }
        let mut it = t.split_whitespace();
        let (Some(n), Some(what)) = (it.next(), it.next()) else { continue };
        let Ok(n) = n.parse::<u64>() else { continue };
        if it.next().is_some() {
            continue;
        }
        if what == "cells" {
            cells = n;
        } else if what.starts_with('$') || what.starts_with('\\') {
            // `$_AND_` and friends are yosys's internal gates, `\name` a
            // submodule instance count; everything else on a stat line is prose.
            cell_counts.insert(what.to_string(), n);
        }
    }

    let depth = log
        .rfind("Longest topological path in")
        .and_then(|i| log[i..].lines().next())
        .and_then(|l| l.split("length=").nth(1))
        .and_then(|s| s.trim_end_matches("):").trim_end_matches(')').parse::<u64>().ok())
        .unwrap_or(0);

    let mut flops = 0u64;
    let mut area_ge = 0.0;
    let mut unknown_cells = Vec::new();
    for (name, n) in &cell_counts {
        if name == "$scopeinfo" {
            continue;
        }
        if is_flop(name) {
            flops += n;
        }
        match cfg.synth.gate_equivalents.get(name) {
            Some(ge) => area_ge += ge * *n as f64,
            None => {
                area_ge += default_ge(name) * *n as f64;
                unknown_cells.push(name.clone());
            }
        }
    }

    let (area, source) = match chip_area {
        Some(a) if used_liberty => (a, "liberty".to_string()),
        _ => (area_ge, "nand2-equivalents".to_string()),
    };

    Ok(SynthResult {
        core: core.to_string(),
        variant: variant.to_string(),
        cells,
        flops,
        area_ge: area,
        area_source: source,
        depth,
        est_freq_mhz: 0.0,
        cell_counts,
        unknown_cells,
    })
}

fn is_flop(name: &str) -> bool {
    name.starts_with("$_DFF")
        || name.starts_with("$_SDFF")
        || name.starts_with("$_ALDFF")
        || name.starts_with("$_DLATCH")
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
