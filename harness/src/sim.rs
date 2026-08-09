//! Verilating a variant and running a program on it.
//!
//! One simulator binary per (core, variant, trace) triple, cached under
//! build/sim/. Verilating frost takes a couple of seconds, so a sweep over ten
//! variants pays that once and then runs at a few megahertz.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Deserialize;

use crate::config::{Config, Core, Variant};
use crate::toolchain::Toolchain;
use crate::{Error, Result, cmd, fs};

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

    /// Everything the simulator is made of. Parameters live in cores.toml, so
    /// that one is an input too: a variant is a rebuild, not just a flag.
    fn inputs(&self, sources: &[PathBuf]) -> Vec<PathBuf> {
        const OWN: &[&str] = &[
            "cores.toml",
            "rtl/cold_defs.svh",
            "sim/cold_tb.cpp",
            "sim/memory.h",
            "sim/cold_events.h",
        ];
        sources.iter().cloned().chain(OWN.iter().map(|f| self.root.join(f))).collect()
    }

    pub fn build(&self, core: &Core, variant: &Variant) -> Result<PathBuf> {
        let sources = core.sources(&self.root)?;
        if sources.is_empty() {
            return Err(Error::NoSources { core: core.name.clone(), dir: core.dir.clone() });
        }
        let bin = self.binary(core, variant);
        if !fs::stale(&bin, self.inputs(&sources)) {
            return Ok(bin);
        }

        let dir = self.dir(core, variant);
        fs::create_dir(&dir)?;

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

        cmd::run(&mut cmd, self.verbose)?;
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
    /// The defaults from cores.toml; the command line then overrides what it
    /// was asked to.
    pub fn new(cfg: &Config) -> RunOptions {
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
) -> Result<RunResult> {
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
    // The simulator writes these itself, but it will not make the directory.
    for (flag, path) in
        [("--json", &opt.json), ("--vcd", &opt.vcd), ("--commit-log", &opt.commit_log)]
    {
        if let Some(path) = path {
            if let Some(parent) = path.parent() {
                fs::create_dir(parent)?;
            }
            cmd.arg(flag).arg(path);
        }
    }

    let out = cmd::output(&mut cmd, verbose)?;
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
    pub fn load(path: &Path) -> Result<Report> {
        fs::read_json(path)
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
    let Ok(text) = fs::read(&root.join("sim/cold_events.h")) else { return Vec::new() };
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
    use crate::tree::Tree;

    const TABLE: &str = r#"
static const EventInfo kEvents[] = {
    {"stall_fetch",  "cycles decode was starved by the fetch unit",   true },
    {"branch_miss",  "retired conditional branches mispredicted",     false},
};
"#;

    #[test]
    fn events_are_read_with_their_help_text() {
        let tree = Tree::new();
        tree.write("sim/cold_events.h", TABLE);
        let events = event_table(tree.path());
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].name, "stall_fetch");
        assert_eq!(events[0].help, "cycles decode was starved by the fetch unit");
        assert!(events[0].is_cycle, "a stall is counted in cycles");
        assert_eq!(events[1].name, "branch_miss");
        assert!(!events[1].is_cycle, "a mispredict is counted in events");
    }

    /// It decorates a run that already produced numbers, so it never fails.
    #[test]
    fn absent_table_is_empty_rather_than_an_error() {
        assert!(event_table(Tree::new().path()).is_empty());
    }

    /// The repository's own table, which is what every `--events` run prints.
    #[test]
    fn every_event_here_explains_itself() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let events = event_table(root);
        assert!(events.len() >= 18, "{} events", events.len());
        for event in &events {
            assert!(!event.help.is_empty(), "{} has help text", event.name);
        }
        assert!(events.iter().any(|e| e.is_cycle) && events.iter().any(|e| !e.is_cycle));
    }
}
