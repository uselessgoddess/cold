//! Verilating a variant and running a program on it.
//!
//! One simulator binary per (core, variant, trace) triple, cached under
//! build/sim/. Verilating frost takes a couple of seconds, so a sweep over ten
//! variants pays that once and then runs at a few megahertz.

use crate::config::{Config, Core, Variant};
use crate::sw::pretty;
use crate::toolchain::Toolchain;
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::process::Command;

pub struct SimBuilder<'a> {
    pub tc: &'a Toolchain,
    pub root: PathBuf,
    pub trace: bool,
    pub verbose: bool,
}

impl<'a> SimBuilder<'a> {
    pub fn dir(&self, core: &Core, variant: &Variant) -> PathBuf {
        let flavour = if self.trace { "trace" } else { "fast" };
        self.root.join("build/sim").join(&core.name).join(&variant.name).join(flavour)
    }

    pub fn binary(&self, core: &Core, variant: &Variant) -> PathBuf {
        self.dir(core, variant).join("cold_sim")
    }

    /// Rebuild when any source, the testbench, or cores.toml is newer than the
    /// binary. Parameters live in cores.toml, so that last one is not optional.
    fn stale(&self, core: &Core, variant: &Variant, sources: &[PathBuf]) -> bool {
        let bin = self.binary(core, variant);
        let Ok(t) = bin.metadata().and_then(|m| m.modified()) else { return true };
        let mut inputs: Vec<PathBuf> = sources.to_vec();
        inputs.push(self.root.join("cores.toml"));
        inputs.push(self.root.join("rtl/cold_defs.svh"));
        for f in ["cold_tb.cpp", "memory.h", "cold_events.h"] {
            inputs.push(self.root.join("sim").join(f));
        }
        inputs.iter().any(|p| match p.metadata().and_then(|m| m.modified()) {
            Ok(s) => s > t,
            Err(_) => true,
        })
    }

    pub fn build(&self, core: &Core, variant: &Variant) -> Result<PathBuf, String> {
        let sources = core.sources(&self.root).map_err(|e| format!("{}: {e}", core.dir))?;
        if sources.is_empty() {
            return Err(format!("core `{}` has no .sv files in {}", core.name, core.dir));
        }
        let bin = self.binary(core, variant);
        if !self.stale(core, variant, &sources) {
            return Ok(bin);
        }

        let dir = self.dir(core, variant);
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;

        let mut cflags = format!("-O2 -std=c++17 -I{}", self.root.join("sim").display());
        if self.trace {
            cflags.push_str(" -DCOLD_TRACE");
        }

        let mut cmd = Command::new(&self.tc.verilator);
        cmd.current_dir(&self.root)
            .args(["--cc", "--exe", "--build", "-j", "0", "-O3"])
            // verilator wants the directory glued to the flag; `-I dir` is read
            // as a source file called `dir`.
            .arg(format!("-I{}", self.root.join("rtl").display()))
            .args(["-CFLAGS", &cflags])
            .args(["--top-module", "cold_top"])
            .arg("--Mdir")
            .arg(&dir)
            .args(["-o", "cold_sim"]);
        if self.trace {
            cmd.arg("--trace");
        }
        for (k, v) in &variant.params {
            cmd.arg(format!("-G{k}={v}"));
        }
        cmd.args(&sources).arg(self.root.join("sim/cold_tb.cpp"));

        if self.verbose {
            eprintln!("+ {}", pretty(&cmd));
        }
        let out = cmd.output().map_err(|e| format!("{}: {e}", self.tc.verilator))?;
        if !out.status.success() {
            return Err(format!(
                "verilating {}/{} failed:\n{}{}",
                core.name,
                variant.name,
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            ));
        }
        Ok(bin)
    }
}

/// One run of one program on one simulator.
pub struct RunOptions {
    pub json: Option<PathBuf>,
    pub vcd: Option<PathBuf>,
    pub commit_log: Option<PathBuf>,
    pub quiet: bool,
    pub max_cycles: u64,
    pub mem_base: u64,
    pub mem_size: u64,
    pub imem_latency: u32,
    pub dmem_latency: u32,
}

impl RunOptions {
    pub fn from_config(cfg: &Config) -> RunOptions {
        RunOptions {
            json: None,
            vcd: None,
            commit_log: None,
            quiet: true,
            max_cycles: cfg.defaults.max_cycles,
            mem_base: cfg.defaults.mem_base,
            mem_size: cfg.defaults.mem_size,
            imem_latency: cfg.defaults.imem_latency,
            dmem_latency: cfg.defaults.dmem_latency,
        }
    }
}

pub struct RunResult {
    pub status: i32,
    pub stdout: String,
    pub stderr: String,
    pub report: Option<Report>,
}

pub fn run(
    sim: &Path,
    elf: &Path,
    core: &str,
    variant: &str,
    opt: &RunOptions,
    verbose: bool,
) -> Result<RunResult, String> {
    let mut cmd = Command::new(sim);
    cmd.arg(elf)
        .args(["--core", core, "--variant", variant])
        .arg("--max-cycles")
        .arg(opt.max_cycles.to_string())
        .arg("--mem-base")
        .arg(format!("0x{:x}", opt.mem_base))
        .arg("--mem-size")
        .arg(opt.mem_size.to_string())
        .arg("--imem-latency")
        .arg(opt.imem_latency.to_string())
        .arg("--dmem-latency")
        .arg(opt.dmem_latency.to_string());
    if opt.quiet {
        cmd.arg("--quiet");
    }
    if let Some(p) = &opt.json {
        std::fs::create_dir_all(p.parent().unwrap()).ok();
        cmd.arg("--json").arg(p);
    }
    if let Some(p) = &opt.vcd {
        std::fs::create_dir_all(p.parent().unwrap()).ok();
        cmd.arg("--vcd").arg(p);
    }
    if let Some(p) = &opt.commit_log {
        std::fs::create_dir_all(p.parent().unwrap()).ok();
        cmd.arg("--commit-log").arg(p);
    }

    if verbose {
        eprintln!("+ {}", pretty(&cmd));
    }
    let out = cmd.output().map_err(|e| format!("{}: {e}", sim.display()))?;
    // A simulator that died before writing its JSON leaves the previous run's
    // file behind, and a stale row in a comparison table is worse than a gap.
    let report = opt
        .json
        .as_ref()
        .and_then(|p| Report::load(p).ok())
        .filter(|r| r.core == core && r.variant == variant && Path::new(&r.program) == elf);
    Ok(RunResult {
        status: out.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        report,
    })
}

// ---------------------------------------------------------------------------
// The JSON the testbench writes.
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Deserialize)]
pub struct Report {
    pub core: String,
    pub variant: String,
    pub program: String,
    pub status: String,
    pub exit_code: i64,
    #[serde(default)]
    pub imem_latency: u32,
    #[serde(default)]
    pub dmem_latency: u32,
    #[serde(default)]
    pub has_roi: bool,
    pub total: Counters,
    #[serde(default)]
    pub roi: Option<Counters>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Counters {
    pub cycles: u64,
    pub instret: u64,
    pub ipc: f64,
    #[serde(default)]
    pub host_seconds: f64,
    #[serde(default)]
    pub host_khz: f64,
    #[serde(default)]
    pub events: std::collections::BTreeMap<String, u64>,
}

impl Counters {
    pub fn event(&self, name: &str) -> u64 {
        self.events.get(name).copied().unwrap_or(0)
    }

    /// Add another run's counters into this one, for a total over a suite.
    /// Cycles and events add; ipc is recomputed, because the average of two
    /// ratios is not the ratio of the two sums and only one of those is true.
    pub fn add(&mut self, o: &Counters) {
        self.cycles += o.cycles;
        self.instret += o.instret;
        self.host_seconds += o.host_seconds;
        self.ipc = if self.cycles > 0 { self.instret as f64 / self.cycles as f64 } else { 0.0 };
        self.host_khz = 0.0;
        for (k, v) in &o.events {
            *self.events.entry(k.clone()).or_insert(0) += v;
        }
    }
}

impl Report {
    pub fn load(path: &Path) -> Result<Report, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// The numbers a benchmark actually wants compared: the region of interest
    /// when the program marked one, the whole program otherwise.
    pub fn measured(&self) -> &Counters {
        self.roi.as_ref().filter(|_| self.has_roi).unwrap_or(&self.total)
    }
}

// ---------------------------------------------------------------------------
// The probe event table
// ---------------------------------------------------------------------------

/// One probe counter, as sim/cold_events.h describes it.
pub struct Event {
    pub name: String,
    pub help: String,
    /// True for "cycles lost to X", false for "times X happened". The two
    /// answer different questions and are never added together.
    pub is_cycle: bool,
}

/// Read the event table out of sim/cold_events.h.
///
/// The simulator already puts the counts in its report; what it does not put
/// there is what they mean, and a column called `stall_muldiv` is only useful
/// next to the sentence explaining it. `cold doctor` guarantees this file
/// agrees with the RTL, so parsing it is parsing the truth.
///
/// A file that will not parse gives an empty table rather than an error: this
/// is decoration for a run that already happened.
pub fn event_table(root: &Path) -> Vec<Event> {
    let Ok(text) = std::fs::read_to_string(root.join("sim/cold_events.h")) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        if !t.starts_with("{\"") {
            continue;
        }
        // {"name", "help", is_cycle},
        let mut quoted = t.split('"').skip(1).step_by(2);
        let (Some(name), Some(help)) = (quoted.next(), quoted.next()) else { continue };
        let tail = t.rsplit('"').next().unwrap_or("");
        out.push(Event {
            name: name.to_string(),
            help: help.to_string(),
            is_cycle: tail.contains("true"),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;

    const TABLE: &str = r#"
static const EventInfo kEvents[] = {
    {"stall_fetch",  "cycles decode was starved by the fetch unit",   true },
    {"branch_miss",  "retired conditional branches mispredicted",     false},
};
"#;

    #[test]
    fn the_event_table_is_read_with_its_help_text() {
        let t = TempDir::new("events");
        t.write("sim/cold_events.h", TABLE);
        let ev = event_table(t.path());
        assert_eq!(ev.len(), 2);
        assert_eq!(ev[0].name, "stall_fetch");
        assert_eq!(ev[0].help, "cycles decode was starved by the fetch unit");
        assert!(ev[0].is_cycle, "a stall is counted in cycles");
        assert_eq!(ev[1].name, "branch_miss");
        assert!(!ev[1].is_cycle, "a mispredict is counted in events");
    }

    /// It decorates a run that already produced numbers, so it never fails.
    #[test]
    fn a_table_that_is_not_there_is_empty_rather_than_an_error() {
        let t = TempDir::new("events-missing");
        assert!(event_table(t.path()).is_empty());
    }

    /// The repository's own table, which is what every `--events` run prints.
    #[test]
    fn every_event_in_this_repository_explains_itself() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("harness/..");
        let ev = event_table(root);
        assert!(ev.len() >= 18, "{} events", ev.len());
        for e in &ev {
            assert!(!e.help.is_empty(), "{} has help text", e.name);
        }
        assert!(ev.iter().any(|e| e.is_cycle) && ev.iter().any(|e| !e.is_cycle));
    }
}
