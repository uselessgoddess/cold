//! The commands, and the machinery they share.
//!
//! Everything here works on a *design*, a core paired with one of its
//! variants, because that is the unit that gets built, run, synthesised and
//! printed. `label` names one, and the name it produces is both the first
//! column of every table and the key of every map.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use cold::config::{Cannot, Design};
use cold::report::{MODEL_FOOTNOTE, Table, num, si_energy, si_time};
use cold::sim::{self, SimBuilder};
use cold::sw::{self, Program, SwBuilder};
use cold::synth::{self, SynthResult};
use cold::{Config, Toolchain, doctor, report, toolchain};
use rayon::prelude::*;

use super::args::Options;
use super::events;

pub struct Harness {
    pub root: PathBuf,
    pub cfg: Config,
    pub options: Options,
}

/// Synthesis results by design. Absent means yosys was not asked, or answered
/// with an error that has already been printed; either way the tables lose
/// their area and frequency columns rather than the whole run.
pub type Synths = BTreeMap<String, SynthResult>;

pub fn label((core, variant): Design) -> String {
    format!("{}/{}", core.name, variant.name)
}

/// The two suites, which differ in where their programs come from and in what
/// a run of them is worth reporting.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Suite {
    Tests,
    Bench,
}

impl Suite {
    pub fn dir(self) -> &'static str {
        match self {
            Suite::Tests => "tests",
            Suite::Bench => "bench",
        }
    }
}

impl fmt::Display for Suite {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.dir())
    }
}

/// What a suite compiled down to for one variant, including what it did not.
#[derive(Default)]
pub struct Built {
    pub programs: Vec<(Program, PathBuf)>,
    /// Programs this ISA cannot even assemble, kept so the table can say so.
    pub skipped: Vec<Program>,
    /// Programs the core declares it cannot pass, with the reason it gives.
    pub cannot: Vec<(Program, String)>,
}

// ---------------------------------------------------------------------------
// The machinery
// ---------------------------------------------------------------------------

impl Harness {
    pub fn load(options: Options) -> Result<Harness> {
        let root = toolchain::find_root()?;
        let cfg = Config::load(&root.join("cores.toml"))?;
        Ok(Harness { root, cfg, options })
    }

    pub fn designs(&self) -> Result<Vec<Design<'_>>> {
        Ok(self.cfg.select(self.options.core.as_deref(), &self.options.variants)?)
    }

    pub fn toolchain(&self) -> Result<Toolchain> {
        Ok(Toolchain::detect(&self.root.join("build/doctor"))?)
    }

    pub fn simulators<'a>(&self, tc: &'a Toolchain, trace: bool) -> SimBuilder<'a> {
        SimBuilder { tc, root: self.root.clone(), trace, verbose: self.options.verbose }
    }

    /// Every program of a suite, which for `tests` also means riscv-tests when
    /// it has been fetched. Keeping them under one suite name is deliberate:
    /// "run all tests" should be one command, and a core that passes ours and
    /// fails the official ones has not passed.
    fn programs(&self, suite: Suite) -> Result<Vec<Program>> {
        let root = &self.root;
        let mut progs = sw::discover(root, suite.dir())?;
        match suite {
            Suite::Tests => progs.extend(sw::riscv_tests(root)?),
            Suite::Bench => {
                progs.extend(sw::coremark(root)?);
                progs.extend(sw::dhrystone(root)?);
                progs.extend(sw::embench(root)?);
            }
        }
        Ok(progs)
    }

    /// Compile a suite for one ISA, keeping the programs it left out and why.
    /// `wanted` is the list from the command line; empty means all, and
    /// `cannot` is the core's own list of programs it declares it cannot pass --
    /// empty when there is no core in the question, as in `cold build`.
    pub fn compile(
        &self,
        tc: &Toolchain,
        isa: &str,
        cannot: &Cannot,
        suite: Suite,
        wanted: &[String],
    ) -> Result<Built> {
        // `--opt O3` and `--opt -O3` are the same request; the builder writes
        // the dash, and typing it twice should not produce `--O3`.
        let opt = self.options.opt.trim_start_matches('-');
        let sw = SwBuilder::new(tc, &self.root, isa, opt, self.options.verbose);
        let mut built = Built::default();
        for prog in self.programs(suite)? {
            if !wanted.is_empty() && !wanted.contains(&prog.name) {
                continue;
            }
            if prog.muldiv && !isa.contains('m') {
                built.skipped.push(prog);
            } else if let Some(why) = cannot.get(&prog.name) {
                built.cannot.push((prog, why.clone()));
            } else {
                let elf = sw.build(&prog)?;
                built.programs.push((prog, elf));
            }
        }
        Ok(built)
    }

    /// Build a suite and a simulator for every selected design and hand them
    /// to `each`, which reports whether that design was happy.
    fn for_each_design(
        &self,
        tc: &Toolchain,
        designs: &[Design],
        suite: Suite,
        wanted: &[String],
        mut each: impl FnMut(Design, &Path, &Built) -> Result<bool>,
    ) -> Result<bool> {
        let sims = self.simulators(tc, false);
        let mut ok = true;
        let mut any = false;
        for &(core, variant) in designs {
            let built = self.compile(tc, &variant.isa, &core.cannot, suite, wanted)?;
            if built.programs.is_empty() {
                continue;
            }
            any = true;
            let sim = sims.build(core, variant)?;
            ok &= each((core, variant), &sim, &built)?;
        }
        if !any {
            match wanted {
                [] => bail!("no programs in sw/{suite}"),
                _ => bail!("no program in sw/{suite} is called {}", wanted.join(" or ")),
            }
        }
        Ok(ok)
    }

    /// Synthesise every design at once. One yosys per design and one design per
    /// thread: they share nothing, so the only limit is how many cores there
    /// are and how many the person at the keyboard is willing to give up.
    pub fn synth_all(&self, tc: &Toolchain, designs: &[Design]) -> Result<Synths> {
        let Some(yosys) = &tc.yosys else {
            eprintln!("cold: yosys not found, so area, frequency and energy are omitted");
            return Ok(Synths::new());
        };
        let jobs = self.options.jobs.unwrap_or(0);
        let pool = rayon::ThreadPoolBuilder::new().num_threads(jobs).build()?;
        Ok(pool.install(|| {
            designs
                .par_iter()
                .filter_map(|&(core, variant)| {
                    let force = self.options.force;
                    let synth =
                        synth::synth(yosys, &self.root, &self.cfg, core, variant, force, self.v());
                    match synth {
                        Ok(result) => Some((label((core, variant)), result)),
                        // One design that will not map is a missing row, not a
                        // failed sweep: the others still have something to say.
                        Err(e) => {
                            eprintln!("cold: {e}");
                            None
                        }
                    }
                })
                .collect()
        }))
    }

    /// The memory model a run uses: cores.toml, then whatever the command line
    /// overrode.
    pub fn run_options(&self) -> sim::RunOptions {
        let mut o = sim::RunOptions::new(&self.cfg);
        o.imem_latency = self.options.imem_latency.unwrap_or(o.imem_latency);
        o.dmem_latency = self.options.dmem_latency.unwrap_or(o.dmem_latency);
        o.max_cycles = self.options.max_cycles.unwrap_or(o.max_cycles);
        o
    }

    pub fn json_path(&self, design: Design, suite: &str, program: &str) -> PathBuf {
        self.options
            .json_dir
            .clone()
            .unwrap_or_else(|| self.root.join("build/report"))
            .join(&design.0.name)
            .join(&design.1.name)
            .join(suite)
            .join(format!("{program}.json"))
    }

    pub fn v(&self) -> bool {
        self.options.verbose
    }
}

/// The testbench already knows whether the program passed, faulted, ran out of
/// cycles or exited non-zero, so the harness repeats its word rather than
/// deriving one from the exit status. `fail` carries the exit code, because the
/// test programs exit with the number of the check that failed.
fn verdict(rep: &sim::Report) -> String {
    match rep.status.as_str() {
        "pass" => "pass".into(),
        "fail" => format!("FAIL (exit {})", rep.exit_code),
        other => other.to_uppercase(),
    }
}

/// The last few lines of a run that went wrong, which is where the testbench
/// says what it was unhappy about.
fn tail(run: &sim::RunResult) {
    if run.status == 0 {
        return;
    }
    let last: Vec<&str> = run.stdout.lines().rev().take(3).collect();
    for line in last.into_iter().rev().chain(run.stderr.lines().take(3)) {
        eprintln!("      {line}");
    }
}

// ---------------------------------------------------------------------------
// doctor, list, clean
// ---------------------------------------------------------------------------

impl Harness {
    pub fn doctor(&self) -> bool {
        let found = doctor::examine(&self.root, &self.cfg);
        for (group, checks) in [("tools", &found.tools), ("repository", &found.repository)] {
            // The group names the column it heads; the state column needs no
            // header, because `ok` and `BROKEN` say what they are. The repository
            // checks find nothing -- they check that two things agree -- so that
            // column is there only when something can fill it.
            let finds = checks.iter().any(|c| !c.found.is_empty());
            let mut headers = vec!["", group];
            if finds {
                headers.push("found");
            }
            headers.push("note");
            let mut table = Table::new(&headers).left_align_all();
            for check in checks {
                let mut cells = vec![check.state.to_string(), check.name.clone()];
                if finds {
                    cells.push(check.found.clone());
                }
                cells.push(check.detail.clone());
                table.row(&cells);
            }
            println!("{}\n", table.render());
        }
        match found.healthy() {
            true => println!("everything the harness needs is here."),
            false => println!("fix the lines above before trusting a number out of this harness."),
        }
        found.healthy()
    }

    pub fn list(&self) {
        for core in &self.cfg.cores {
            println!("{}  {}", core.name, core.desc);
            let mut table =
                Table::new(&["variant", "isa", "parameters", "description"]).left_align_all();
            for v in &core.variants {
                let params: Vec<String> =
                    v.params.iter().map(|(k, val)| format!("{k}={val}")).collect();
                let name = if v.default { format!("{} *", v.name) } else { v.name.clone() };
                let params = if params.is_empty() { "-".into() } else { params.join(" ") };
                table.row(&[name, v.isa.clone(), params, v.desc.clone()]);
            }
            table.print();
            println!("\n* the default; pass -V NAME or -V all to widen the selection");
        }
    }

    pub fn clean(&self) -> Result<bool> {
        let build = self.root.join("build");
        if build.exists() {
            std::fs::remove_dir_all(&build)
                .with_context(|| format!("removing {}", build.display()))?;
            println!("removed {}", build.display());
        }
        Ok(true)
    }
}

// ---------------------------------------------------------------------------
// build
// ---------------------------------------------------------------------------

impl Harness {
    pub fn build(&self, wanted: &[String]) -> Result<bool> {
        let tc = self.toolchain()?;
        let designs = self.designs()?;

        // One build of the software per ISA, not per variant: two variants that
        // run rv32im run the same bytes, and building them twice would only
        // make the second one look fast.
        let mut done = Vec::new();
        for &(_, variant) in &designs {
            if done.contains(&&variant.isa) {
                continue;
            }
            done.push(&variant.isa);
            for suite in [Suite::Tests, Suite::Bench] {
                // No core in the question, only an ISA, so nothing is declared
                // unpassable: `cold build` compiles everything and leaves the
                // judging to `cold test`.
                let built = self.compile(&tc, &variant.isa, &Cannot::new(), suite, wanted)?;
                if !built.programs.is_empty() {
                    println!("sw  {:<6} {suite:<6} {} programs", variant.isa, built.programs.len());
                }
            }
        }

        let sims = self.simulators(&tc, false);
        for &(core, variant) in &designs {
            let bin = sims.build(core, variant)?;
            println!("sim {:<6} {:<10} {}", core.name, variant.name, bin.display());
        }
        Ok(true)
    }
}

// ---------------------------------------------------------------------------
// test
// ---------------------------------------------------------------------------

impl Harness {
    pub fn test(&self, wanted: &[String]) -> Result<bool> {
        let tc = self.toolchain()?;
        let designs = self.designs()?;
        self.for_each_design(&tc, &designs, Suite::Tests, wanted, |design, sim, built| {
            self.test_one(design, sim, built)
        })
    }

    fn test_one(&self, design: Design, sim: &Path, built: &Built) -> Result<bool> {
        let (core, variant) = design;
        println!("{}  {}", label(design), variant.desc);
        let mut table = Table::new(&["test", "result", "cycles", "instret", "ipc", "sim khz"]);
        let mut ok = true;

        // A row with no numbers in it. The first kind is not a pass and not a
        // failure: this variant's ISA has no M extension, so the test does not
        // apply, and saying so beats leaving it out. The second is a judgement
        // the core made in cores.toml; its reason is printed under the table,
        // where there is room for a sentence.
        let unrun = |name: &str, why: String| {
            [name.to_string(), why, "-".into(), "-".into(), "-".into(), "-".into()]
        };
        for prog in &built.skipped {
            table.row(&unrun(&prog.name, format!("skip ({})", variant.isa)));
        }
        for (prog, _) in &built.cannot {
            table.row(&unrun(&prog.name, "skip (declared)".into()));
        }

        let mut passed = 0usize;
        for (prog, elf) in &built.programs {
            let mut o = self.run_options();
            o.json = Some(self.json_path(design, &prog.suite, &prog.name));
            let run = sim::run(sim, elf, &core.name, &variant.name, &o, self.v())?;
            ok &= run.status == 0;
            match &run.report {
                Some(rep) => {
                    let c = &rep.total;
                    passed += usize::from(rep.status == "pass");
                    table.row(&[
                        prog.name.clone(),
                        verdict(rep),
                        num(c.cycles),
                        num(c.instret),
                        format!("{:.3}", c.ipc),
                        format!("{:.0}", c.host_khz),
                    ]);
                }
                // No JSON means the simulator did not get far enough to write
                // one, so the exit status is all there is to report.
                None => table.row(&unrun(&prog.name, format!("NO REPORT (exit {})", run.status))),
            }
            tail(&run);
        }
        table.print();

        println!("\n{passed}/{} passed", built.programs.len());
        for (prog, why) in &built.cannot {
            println!("{} declares it cannot pass {}: {why}", core.name, prog.name);
        }
        if sw::riscv_tests(&self.root)?.is_empty() {
            println!("riscv-tests is not here; ./sw/fetch-riscv-tests.sh adds the official suite.");
        }
        println!();
        Ok(ok)
    }
}

// ---------------------------------------------------------------------------
// bench
// ---------------------------------------------------------------------------

impl Harness {
    pub fn bench(&self, wanted: &[String]) -> Result<bool> {
        let tc = self.toolchain()?;
        let designs = self.designs()?;
        let synths =
            if self.options.no_synth { Synths::new() } else { self.synth_all(&tc, &designs)? };
        self.for_each_design(&tc, &designs, Suite::Bench, wanted, |design, sim, built| {
            self.bench_one(design, sim, built, synths.get(&label(design)))
        })
    }

    fn bench_one(
        &self,
        design: Design,
        sim: &Path,
        built: &Built,
        synth: Option<&SynthResult>,
    ) -> Result<bool> {
        let (core, variant) = design;
        println!("{}  {}", label(design), variant.desc);
        if let Some(s) = synth {
            println!(
                "  {} gate equivalents, {} flops, {} levels deep, ~{:.0} MHz",
                num(s.area_ge as u64),
                num(s.flops),
                s.depth,
                s.est_freq_mhz
            );
        }
        let mut table = Table::new(&[
            "benchmark",
            "result",
            "cycles",
            "instret",
            "ipc",
            "est time",
            "energy",
            "sim khz",
        ]);
        let mut ok = true;
        let mut memory = String::new();
        let mut counters: Vec<(String, sim::Counters)> = Vec::new();

        for (prog, elf) in &built.programs {
            let mut o = self.run_options();
            o.json = Some(self.json_path(design, Suite::Bench.dir(), &prog.name));
            let run = sim::run(sim, elf, &core.name, &variant.name, &o, self.v())?;
            ok &= run.status == 0;
            match &run.report {
                Some(rep) => {
                    // Straight from the report, not from what we asked for: the
                    // memory model is half the answer, so it is quoted from the
                    // run that produced the numbers.
                    memory = format!(
                        "imem latency {} cycle(s), dmem latency {} cycle(s)",
                        rep.imem_latency, rep.dmem_latency
                    );
                    let c = rep.measured();
                    counters.push((prog.name.clone(), c.clone()));
                    let e = report::estimate(c, synth, &self.cfg.energy);
                    table.row(&[
                        prog.name.clone(),
                        if rep.has_roi { format!("{} (roi)", verdict(rep)) } else { verdict(rep) },
                        num(e.cycles),
                        num(e.instret),
                        format!("{:.3}", e.ipc),
                        e.est_ns.map_or("-".into(), si_time),
                        e.energy_nj.map_or("-".into(), si_energy),
                        // Wall clock is a property of the whole run, not of the
                        // region of interest inside it.
                        format!("{:.0}", rep.total.host_khz),
                    ]);
                }
                None => {
                    table.row(&[prog.name.clone(), format!("NO REPORT (exit {})", run.status)]);
                }
            }
            tail(&run);
        }
        table.print();

        if self.options.events {
            events::table(&self.root, "program", &counters);
        }
        if !memory.is_empty() {
            println!("\n{memory}");
        }
        if sw::coremark(&self.root)?.is_empty() {
            println!("coremark is not here; ./sw/fetch-coremark.sh adds it.");
        }
        if sw::embench(&self.root)?.is_empty() {
            println!("embench is not here; ./sw/fetch-embench.sh adds eighteen more workloads.");
        }
        println!("{MODEL_FOOTNOTE}\n");
        Ok(ok)
    }
}

// ---------------------------------------------------------------------------
// synth
// ---------------------------------------------------------------------------

impl Harness {
    pub fn synth(&self) -> Result<bool> {
        let tc = self.toolchain()?;
        if tc.yosys.is_none() {
            bail!("yosys is not installed; `cold synth` needs it");
        }
        let designs = self.designs()?;
        let results = self.synth_all(&tc, &designs)?;

        // The square micron column only exists when someone put a library in
        // synth/lib, so the table grows a column rather than changing what an
        // existing one means.
        let library = results.values().find_map(|s| s.library.clone());
        let mut columns = vec!["core/variant", "cells", "flops", "area (ge)"];
        if library.is_some() {
            columns.push("area (um2)");
        }
        columns.extend(["depth", "est mhz", "ns/cycle"]);

        let mut table = Table::new(&columns);
        for &design in &designs {
            let Some(s) = results.get(&label(design)) else {
                table.row(&[label(design), "failed".into()]);
                continue;
            };
            let mut row = vec![label(design), num(s.cells), num(s.flops), num(s.area_ge as u64)];
            if library.is_some() {
                row.push(s.area_um2.map_or("-".into(), |a| num(a as u64)));
            }
            row.extend([
                s.depth.to_string(),
                format!("{:.0}", s.est_freq_mhz),
                format!("{:.3}", s.ns_per_cycle()),
            ]);
            table.row(&row);
        }
        table.print();

        let unknown: std::collections::BTreeSet<&String> =
            results.values().flat_map(|s| &s.unknown_cells).collect();
        if !unknown.is_empty() {
            let names: Vec<&str> = unknown.iter().map(|s| s.as_str()).collect();
            println!(
                "\nnote: {} had no entry in [synth.gate_equivalents] and were estimated",
                names.join(", ")
            );
        }
        println!("\ngate equivalents come from cores.toml's table over yosys's generic gates.");
        match &library {
            Some(l) => println!("square microns come from {l}."),
            None => println!("put a library in synth/lib (synth/fetch-liberty.sh) for real area."),
        }
        println!("depth is the longest topological path, a pessimistic proxy for the critical");
        println!("path; frequency is depth x cores.toml's ns_per_level.");
        Ok(results.len() == designs.len())
    }
}

// ---------------------------------------------------------------------------
// run, dis
// ---------------------------------------------------------------------------

impl Harness {
    /// One program on one variant, with the simulator's own output left alone:
    /// this is the command you reach for when you want to read what happened,
    /// not a table of what it cost.
    pub fn run_one(
        &self,
        elf: &Path,
        vcd: Option<PathBuf>,
        commit_log: Option<PathBuf>,
    ) -> Result<bool> {
        if !elf.is_file() {
            bail!("{}: not a file", elf.display());
        }
        let tc = self.toolchain()?;
        let designs = self.designs()?;
        let design = *designs.first().expect("select yields at least one design");
        let (core, variant) = design;

        // A waveform needs a simulator that was built to write one, which is a
        // different binary; asking for a VCD is asking for that build.
        let sims = self.simulators(&tc, vcd.is_some());
        let sim = sims.build(core, variant)?;

        let program = elf.file_stem().unwrap_or_default().to_string_lossy();
        let mut o = self.run_options();
        o.quiet = false;
        o.json = Some(self.json_path(design, "run", &program));
        o.vcd = vcd;
        o.commit_log = commit_log;

        let run = sim::run(&sim, elf, &core.name, &variant.name, &o, self.v())?;
        print!("{}", run.stdout);
        eprint!("{}", run.stderr);
        if let Some(rep) = &run.report {
            let c = rep.measured();
            eprintln!(
                "{} cycles, {} instructions, ipc {:.3}, simulated in {:.2}s ({:.0} kHz){}",
                num(c.cycles),
                num(c.instret),
                c.ipc,
                rep.total.host_seconds,
                rep.total.host_khz,
                if rep.has_roi { ", region of interest only" } else { "" }
            );
            if self.options.events {
                events::one_run(&self.root, c, if rep.has_roi { "roi" } else { "whole program" });
            }
        }
        for (what, path) in [("waveform", &o.vcd), ("commit log", &o.commit_log)] {
            if let Some(path) = path {
                eprintln!("{what}: {}", path.display());
            }
        }
        Ok(run.status == 0)
    }

    /// Reading the disassembly is half of understanding why a variant took the
    /// cycles it did, and finding the right objdump on a machine with four
    /// LLVMs installed is exactly the sort of thing a harness should do for you.
    pub fn dis(&self, elf: &Path) -> Result<bool> {
        let tc = self.toolchain()?;
        let objdump =
            tc.objdump.context("no llvm-objdump or riscv objdump found; run `cold doctor`")?;
        let status = Command::new(&objdump)
            .args(["-d", "--no-show-raw-insn", "-M", "no-aliases"])
            .arg(elf)
            .status()
            .with_context(|| format!("running {objdump}"))?;
        Ok(status.success())
    }
}
