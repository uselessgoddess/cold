//! cold -- a harness for experimenting with CPU core ideas.
//!
//! The whole point is that trying an idea should be one command and reading
//! the result should be one table. Everything else here is in service of that:
//!
//!   cold doctor              is this machine able to produce a trustworthy number
//!   cold build               software and simulators
//!   cold test                does the core still obey the ISA
//!   cold bench               what does it cost
//!   cold synth               what does it cost in gates
//!   cold compare a b c       the table that answers "did my idea help"
//!   cold run prog.elf        one program, with a waveform if you want one
//!   cold list                what cores and variants exist
//!   cold clean

mod config;
mod doctor;
mod report;
mod sim;
mod sw;
mod synth;
#[cfg(test)]
mod testutil;
mod toolchain;

use config::{Config, Core, Variant};
use report::{num, ratio, si_energy, si_time, Table, MODEL_FOOTNOTE};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const USAGE: &str = "\
cold -- a harness for experimenting with CPU core ideas

usage: cold <command> [options]

commands:
  doctor                   check the toolchain and this repository's invariants
  list                     the cores and variants in cores.toml
  build                    build the software and the simulators
  test [name...]           run the test programs; the ISA conformance gate
  bench [name...]          run the benchmarks and report cycles, time and energy
  synth                    map the design to gates and report area and depth
  compare <variant>...     one table, every metric, every variant side by side
  run <program.elf>        one program on one variant
  dis <program.elf>        disassemble a built program
  clean                    remove build/

selection (accepted by build, test, bench, synth, compare, run):
  -c, --core NAME          which core             (default: every core)
  -V, --variant NAME       which variant, comma separated, or `all`
                           (default: the one marked default = true)

options:
  -j, --jobs N             how many simulators or syntheses at once
      --imem-latency N     cycles for an instruction fetch     (default: cores.toml)
      --dmem-latency N     cycles for a data access
      --max-cycles N       give up after this many cycles
      --opt LEVEL          software optimisation level, e.g. O2, Os
      --trace              build simulators with waveform support
      --vcd FILE           write a waveform (implies --trace, `run` only)
      --commit-log FILE    write a retired-instruction log (`run` only)
      --json DIR           also write the raw JSON reports here
      --events             also print the probe counters -- stalls, branches,
                           mispredicts (bench, compare and run)
      --no-synth           skip the area/frequency/energy columns
  -f, --force              rebuild and re-synthesise even if nothing changed
  -v, --verbose            print every command
  -h, --help               this
";

fn main() {
    let code = match real_main() {
        Ok(ok) => {
            if ok {
                0
            } else {
                1
            }
        }
        Err(e) => {
            eprintln!("cold: {e}");
            2
        }
    };
    std::process::exit(code);
}

#[derive(Default)]
struct Args {
    command: String,
    positional: Vec<String>,
    core: Option<String>,
    variants: Option<String>,
    jobs: Option<usize>,
    imem_latency: Option<u32>,
    dmem_latency: Option<u32>,
    max_cycles: Option<u64>,
    opt: Option<String>,
    trace: bool,
    vcd: Option<PathBuf>,
    commit_log: Option<PathBuf>,
    json_dir: Option<PathBuf>,
    events: bool,
    no_synth: bool,
    force: bool,
    verbose: bool,
}

fn parse_args() -> Result<Option<Args>, String> {
    let mut a = Args::default();
    let mut it = std::env::args().skip(1).peekable();
    let next = |it: &mut std::iter::Peekable<_>, flag: &str| -> Result<String, String> {
        let it: &mut std::iter::Peekable<std::iter::Skip<std::env::Args>> = it;
        it.next().ok_or_else(|| format!("{flag} needs a value"))
    };

    while let Some(arg) = it.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                print!("{USAGE}");
                return Ok(None);
            }
            "-c" | "--core" => a.core = Some(next(&mut it, "--core")?),
            "-V" | "--variant" => a.variants = Some(next(&mut it, "--variant")?),
            "-j" | "--jobs" => {
                a.jobs =
                    Some(next(&mut it, "--jobs")?.parse().map_err(|_| "--jobs wants a number")?)
            }
            "--imem-latency" => {
                a.imem_latency = Some(
                    next(&mut it, "--imem-latency")?
                        .parse()
                        .map_err(|_| "--imem-latency wants a number")?,
                )
            }
            "--dmem-latency" => {
                a.dmem_latency = Some(
                    next(&mut it, "--dmem-latency")?
                        .parse()
                        .map_err(|_| "--dmem-latency wants a number")?,
                )
            }
            "--max-cycles" => {
                a.max_cycles = Some(
                    next(&mut it, "--max-cycles")?
                        .parse()
                        .map_err(|_| "--max-cycles wants a number")?,
                )
            }
            "--opt" => a.opt = Some(next(&mut it, "--opt")?.trim_start_matches('-').to_string()),
            "--trace" => a.trace = true,
            "--vcd" => {
                a.vcd = Some(PathBuf::from(next(&mut it, "--vcd")?));
                a.trace = true;
            }
            "--commit-log" => a.commit_log = Some(PathBuf::from(next(&mut it, "--commit-log")?)),
            "--json" => a.json_dir = Some(PathBuf::from(next(&mut it, "--json")?)),
            "--events" => a.events = true,
            "--no-synth" => a.no_synth = true,
            "-f" | "--force" => a.force = true,
            "-v" | "--verbose" => a.verbose = true,
            s if s.starts_with('-') && s.len() > 1 => return Err(format!("unknown option {s}")),
            s => {
                if a.command.is_empty() {
                    a.command = s.to_string();
                } else {
                    a.positional.push(s.to_string());
                }
            }
        }
    }
    if a.command.is_empty() {
        print!("{USAGE}");
        return Ok(None);
    }
    Ok(Some(a))
}

fn real_main() -> Result<bool, String> {
    let Some(args) = parse_args()? else { return Ok(true) };
    let root = toolchain::find_root()?;
    let cfg = Config::load(&root.join("cores.toml"))?;

    match args.command.as_str() {
        "doctor" => Ok(doctor::run(&root, &cfg)),
        "list" => {
            cmd_list(&cfg);
            Ok(true)
        }
        "clean" => {
            let build = root.join("build");
            if build.exists() {
                std::fs::remove_dir_all(&build).map_err(|e| format!("{}: {e}", build.display()))?;
                println!("removed {}", build.display());
            }
            Ok(true)
        }
        "build" => cmd_build(&root, &cfg, &args),
        "test" => cmd_run_suite(&root, &cfg, &args, "tests"),
        "bench" => cmd_run_suite(&root, &cfg, &args, "bench"),
        "synth" => cmd_synth(&root, &cfg, &args),
        "compare" => cmd_compare(&root, &cfg, &args),
        "run" => cmd_run_one(&root, &cfg, &args),
        "dis" => cmd_dis(&root, &args),
        other => Err(format!("unknown command `{other}`; try `cold --help`")),
    }
}

// ---------------------------------------------------------------------------
// Selection
// ---------------------------------------------------------------------------

/// The (core, variant) pairs a command should act on.
fn select<'a>(cfg: &'a Config, args: &Args) -> Result<Vec<(&'a Core, &'a Variant)>, String> {
    let cores: Vec<&Core> = match &args.core {
        Some(name) => {
            vec![cfg.core(name).ok_or_else(|| format!("no core named `{name}` in cores.toml"))?]
        }
        None => cfg.cores.iter().collect(),
    };
    if cores.is_empty() {
        return Err("cores.toml lists no cores".into());
    }

    let mut out = Vec::new();
    for core in cores {
        match args.variants.as_deref() {
            None => {
                let v = core
                    .default_variant()
                    .ok_or_else(|| format!("core `{}` has no variants", core.name))?;
                out.push((core, v));
            }
            Some("all") => out.extend(core.variants.iter().map(|v| (core, v))),
            Some(list) => {
                for name in list.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    let v = core.variant(name).ok_or_else(|| {
                        format!("core `{}` has no variant `{name}`; try `cold list`", core.name)
                    })?;
                    out.push((core, v));
                }
            }
        }
    }
    Ok(out)
}

fn jobs(args: &Args) -> usize {
    args.jobs.unwrap_or_else(|| std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4))
}

// ---------------------------------------------------------------------------
// list
// ---------------------------------------------------------------------------

fn cmd_list(cfg: &Config) {
    for core in &cfg.cores {
        println!("{}  {}", core.name, core.description);
        let mut t = Table::new(&["variant", "isa", "parameters", "description"]).left_align_all();
        for v in &core.variants {
            let params = if v.params.is_empty() {
                "-".to_string()
            } else {
                v.params.iter().map(|(k, val)| format!("{k}={val}")).collect::<Vec<_>>().join(" ")
            };
            let name = if v.default { format!("{} *", v.name) } else { v.name.clone() };
            t.row(&[name, v.isa.clone(), params, v.description.clone()]);
        }
        t.print();
        println!("\n* the default; pass -V NAME or -V all to widen the selection");
    }
}

// ---------------------------------------------------------------------------
// build
// ---------------------------------------------------------------------------

struct Built {
    programs: Vec<(sw::Program, PathBuf)>,
    /// Programs this ISA cannot even assemble, kept so the table can say so.
    skipped: Vec<sw::Program>,
    /// Programs the core declares it cannot pass, with the reason it gives.
    cannot: Vec<(sw::Program, String)>,
}

/// Every program of a suite, which for `tests` also means riscv-tests when it
/// has been fetched. Keeping them under one suite name is deliberate: "run all
/// tests" should be one command, and a core that passes ours and fails the
/// official ones has not passed.
fn suite_programs(root: &Path, suite: &str) -> Result<Vec<sw::Program>, String> {
    let mut progs = sw::discover(root, suite).map_err(|e| format!("sw/{suite}: {e}"))?;
    if suite == "tests" {
        progs.extend(sw::riscv_tests(root).map_err(|e| format!("{}: {e}", sw::RISCV_TESTS))?);
    }
    if suite == "bench" {
        progs.extend(sw::coremark(root).map_err(|e| format!("{}: {e}", sw::COREMARK))?);
        progs.extend(sw::dhrystone(root).map_err(|e| format!("{}: {e}", sw::DHRYSTONE))?);
        progs.extend(sw::embench(root).map_err(|e| format!("{}: {e}", sw::EMBENCH))?);
    }
    Ok(progs)
}

/// Build every program in a suite for one ISA.
///
/// The M-extension filter belongs here rather than at run time: an assembly
/// test full of `div` does not fail on an rv32i core, it fails in the
/// assembler, and a harness that reports that as a test failure is lying.
fn build_sw(
    tc: &toolchain::Toolchain,
    root: &Path,
    suite: &str,
    isa: &str,
    args: &Args,
    filter: &[String],
    cannot: &BTreeMap<String, String>,
) -> Result<Built, String> {
    let builder =
        sw::SwBuilder::new(tc, root, isa, args.opt.as_deref().unwrap_or("O2"), args.verbose);
    let has_m = isa.contains('m');
    let mut built = Built { programs: Vec::new(), skipped: Vec::new(), cannot: Vec::new() };
    for prog in suite_programs(root, suite)? {
        if !filter.is_empty() && !filter.iter().any(|f| f == &prog.name) {
            continue;
        }
        if prog.needs_muldiv && !has_m {
            built.skipped.push(prog);
            continue;
        }
        if let Some(why) = cannot.get(&prog.name) {
            built.cannot.push((prog, why.clone()));
            continue;
        }
        let elf = builder.build(&prog)?;
        built.programs.push((prog, elf));
    }
    Ok(built)
}

fn cmd_build(root: &Path, cfg: &Config, args: &Args) -> Result<bool, String> {
    let tc = toolchain::Toolchain::detect(&root.join("build/doctor"))?;
    let picks = select(cfg, args)?;

    let mut isas: Vec<String> = picks.iter().map(|(_, v)| v.isa.clone()).collect();
    isas.sort();
    isas.dedup();
    for isa in &isas {
        for suite in ["tests", "bench"] {
            // No core here, only an ISA, so nothing is declared unpassable:
            // `cold build` compiles everything and leaves the judging to
            // `cold test`.
            let built = build_sw(&tc, root, suite, isa, args, &args.positional, &BTreeMap::new())?;
            if !built.programs.is_empty() {
                println!("sw  {isa:<6} {suite:<6} {} programs", built.programs.len());
            }
        }
    }

    let sb = sim::SimBuilder {
        tc: &tc,
        root: root.to_path_buf(),
        trace: args.trace,
        verbose: args.verbose,
    };
    for (core, variant) in &picks {
        let bin = sb.build(core, variant)?;
        println!("sim {:<6} {:<10} {}", core.name, variant.name, bin.display());
    }
    Ok(true)
}

// ---------------------------------------------------------------------------
// test / bench
// ---------------------------------------------------------------------------

fn cmd_run_suite(root: &Path, cfg: &Config, args: &Args, suite: &str) -> Result<bool, String> {
    let tc = toolchain::Toolchain::detect(&root.join("build/doctor"))?;
    let picks = select(cfg, args)?;
    let sb = sim::SimBuilder {
        tc: &tc,
        root: root.to_path_buf(),
        trace: args.trace,
        verbose: args.verbose,
    };

    // Synthesis is only worth the wall clock for `bench`, where the answer is
    // "how long would this take on real silicon" rather than "is it correct".
    let want_synth = suite == "bench" && !args.no_synth;
    let synths =
        if want_synth { synth_all(root, cfg, &picks, &tc, args) } else { Default::default() };

    let mut all_ok = true;
    let mut any = false;

    for (core, variant) in &picks {
        let built = build_sw(&tc, root, suite, &variant.isa, args, &args.positional, &core.cannot)?;
        if built.programs.is_empty() {
            continue;
        }
        let bin = sb.build(core, variant)?;
        any = true;

        let s = synths.get(&(core.name.clone(), variant.name.clone()));
        if suite == "tests" {
            all_ok &= run_tests(root, cfg, args, core, variant, &bin, &built)?;
        } else {
            all_ok &= run_bench(root, cfg, args, core, variant, &bin, &built, s)?;
        }
    }

    if !any {
        return Err(format!(
            "no programs in sw/{suite}{}",
            if args.positional.is_empty() {
                String::new()
            } else {
                format!(" matching {}", args.positional.join(", "))
            }
        ));
    }
    Ok(all_ok)
}

fn run_options(cfg: &Config, args: &Args) -> sim::RunOptions {
    let mut o = sim::RunOptions::from_config(cfg);
    if let Some(v) = args.imem_latency {
        o.imem_latency = v;
    }
    if let Some(v) = args.dmem_latency {
        o.dmem_latency = v;
    }
    if let Some(v) = args.max_cycles {
        o.max_cycles = v;
    }
    o
}

fn json_path(
    root: &Path,
    args: &Args,
    core: &str,
    variant: &str,
    suite: &str,
    prog: &str,
) -> PathBuf {
    args.json_dir
        .clone()
        .unwrap_or_else(|| root.join("build/report"))
        .join(core)
        .join(variant)
        .join(suite)
        .join(format!("{prog}.json"))
}

/// The testbench already knows whether the program passed, faulted, ran out of
/// cycles or exited non-zero, so the harness repeats its word rather than
/// re-deriving one from the exit status. `fail` carries the exit code, because
/// the test programs exit with the number of the check that failed.
fn verdict(rep: &sim::Report) -> String {
    match rep.status.as_str() {
        "pass" => "pass".into(),
        "fail" => format!("FAIL (exit {})", rep.exit_code),
        other => other.to_uppercase(),
    }
}

fn run_tests(
    root: &Path,
    cfg: &Config,
    args: &Args,
    core: &Core,
    variant: &Variant,
    bin: &Path,
    built: &Built,
) -> Result<bool, String> {
    println!("{}/{}  {}", core.name, variant.name, variant.description);
    let mut t = Table::new(&["test", "result", "cycles", "instret", "ipc", "sim khz"]);
    let mut ok = true;

    // Not a pass and not a failure: this variant's ISA has no M extension, so
    // the test is not applicable. Saying so beats silently omitting it.
    for prog in &built.skipped {
        t.row(&[
            prog.name.clone(),
            format!("skip ({})", variant.isa),
            "-".into(),
            "-".into(),
            "-".into(),
            "-".into(),
        ]);
    }
    // Also not a failure, and this one is a judgement call the core made in
    // cores.toml rather than something the ISA settles. The reason is printed
    // under the table, where there is room for a sentence.
    for (prog, _) in &built.cannot {
        t.row(&[
            prog.name.clone(),
            "skip (declared)".into(),
            "-".into(),
            "-".into(),
            "-".into(),
            "-".into(),
        ]);
    }

    let mut passed = 0usize;
    for (prog, elf) in &built.programs {
        let mut o = run_options(cfg, args);
        o.json = Some(json_path(root, args, &core.name, &variant.name, &prog.suite, &prog.name));
        let r = sim::run(bin, elf, &core.name, &variant.name, &o, args.verbose)?;
        if r.status != 0 {
            ok = false;
        }
        match &r.report {
            Some(rep) => {
                let c = &rep.total;
                passed += usize::from(rep.status == "pass");
                t.row(&[
                    prog.name.clone(),
                    verdict(rep),
                    num(c.cycles),
                    num(c.instret),
                    format!("{:.3}", c.ipc),
                    format!("{:.0}", c.host_khz),
                ]);
            }
            None => {
                // No JSON means the simulator did not get far enough to write
                // one, so the exit status is all there is to report.
                let why = format!("NO REPORT (exit {})", r.status);
                t.row(&[prog.name.clone(), why, "-".into(), "-".into(), "-".into(), "-".into()]);
            }
        }
        if r.status != 0 {
            for line in r.stdout.lines().rev().take(3).collect::<Vec<_>>().into_iter().rev() {
                eprintln!("      {line}");
            }
            for line in r.stderr.lines().take(3) {
                eprintln!("      {line}");
            }
        }
    }
    t.print();

    println!("\n{passed}/{} passed", built.programs.len());
    for (prog, why) in &built.cannot {
        println!("{} declares it cannot pass {}: {why}", core.name, prog.name);
    }
    if sw::riscv_tests(root).map(|p| p.is_empty()).unwrap_or(true) {
        println!("riscv-tests is not here; ./sw/fetch-riscv-tests.sh adds the official suite.");
    }
    println!();
    Ok(ok)
}

#[allow(clippy::too_many_arguments)]
fn run_bench(
    root: &Path,
    cfg: &Config,
    args: &Args,
    core: &Core,
    variant: &Variant,
    bin: &Path,
    built: &Built,
    s: Option<&synth::SynthResult>,
) -> Result<bool, String> {
    println!("{}/{}  {}", core.name, variant.name, variant.description);
    if let Some(s) = s {
        println!(
            "  {} gate equivalents, {} flops, {} levels deep, ~{:.0} MHz",
            num(s.area_ge as u64),
            num(s.flops),
            s.depth,
            s.est_freq_mhz
        );
    }
    let mut t = Table::new(&[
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
        let mut o = run_options(cfg, args);
        o.json = Some(json_path(root, args, &core.name, &variant.name, "bench", &prog.name));
        let r = sim::run(bin, elf, &core.name, &variant.name, &o, args.verbose)?;
        if r.status != 0 {
            ok = false;
        }
        match &r.report {
            Some(rep) => {
                // Straight from the report, not from what we asked for: the
                // memory model is half the answer, so it is quoted from the run
                // that produced the numbers.
                memory = format!(
                    "imem latency {} cycle(s), dmem latency {} cycle(s)",
                    rep.imem_latency, rep.dmem_latency
                );
                let c = rep.measured();
                counters.push((prog.name.clone(), c.clone()));
                let e = report::estimate(c, s, &cfg.energy);
                t.row(&[
                    prog.name.clone(),
                    if rep.has_roi { format!("{} (roi)", verdict(rep)) } else { verdict(rep) },
                    num(e.cycles),
                    num(e.instret),
                    format!("{:.3}", e.ipc),
                    e.est_ns.map(si_time).unwrap_or_else(|| "-".into()),
                    e.energy_nj.map(si_energy).unwrap_or_else(|| "-".into()),
                    // wall-clock is a property of the whole run, not of the
                    // region of interest inside it
                    format!("{:.0}", rep.total.host_khz),
                ]);
            }
            None => t.row(&[prog.name.clone(), format!("NO REPORT (exit {})", r.status)]),
        }
        if r.status != 0 {
            for line in r.stdout.lines().rev().take(3).collect::<Vec<_>>().into_iter().rev() {
                eprintln!("      {line}");
            }
        }
    }
    t.print();
    if args.events {
        print_suite_events(root, "program", &counters);
    }
    if !memory.is_empty() {
        println!("\n{memory}");
    }
    if sw::coremark(root).map(|p| p.is_empty()).unwrap_or(true) {
        println!("coremark is not here; ./sw/fetch-coremark.sh adds it.");
    }
    if sw::embench(root).map(|p| p.is_empty()).unwrap_or(true) {
        println!("embench is not here; ./sw/fetch-embench.sh adds eighteen more workloads.");
    }
    println!("{MODEL_FOOTNOTE}\n");
    Ok(ok)
}

// ---------------------------------------------------------------------------
// events
//
// The counters that answer the question a cycle count only raises. `cold
// compare` says an idea cost 4% more cycles; these say the branch predictor
// missed twice as often, which is the sentence an experiment is actually
// looking for.
// ---------------------------------------------------------------------------

/// Two tables, because the two kinds of counter answer different questions: a
/// stall is a number of cycles and reads as a share of the run, while a
/// retired multiply is a number of instructions and reads per thousand of them.
fn print_events(root: &Path, c: &sim::Counters, scope: &str) {
    let table = sim::event_table(root);
    if table.is_empty() {
        return;
    }
    let pct = |v: u64, of: u64| {
        if of == 0 {
            "-".to_string()
        } else {
            format!("{:.1}%", v as f64 * 100.0 / of as f64)
        }
    };
    let per_k = |v: u64, of: u64| {
        if of == 0 {
            "-".to_string()
        } else {
            format!("{:.1}", v as f64 * 1000.0 / of as f64)
        }
    };

    println!("\nwhere the cycles went ({scope}, {} cycles)", num(c.cycles));
    let mut t = Table::new(&["cycles lost to", "cycles", "share", "what it counts"]).left_align(3);
    let mut accounted = 0;
    for e in table.iter().filter(|e| e.is_cycle) {
        accounted += c.event(&e.name);
        t.row(&[
            e.name.clone(),
            num(c.event(&e.name)),
            pct(c.event(&e.name), c.cycles),
            e.help.clone(),
        ]);
    }
    t.rule();
    // Not a total: a cycle can be lost to two things at once, and the cycles
    // that were not lost to anything are the ones that retired an instruction.
    t.row(&[
        "sum".to_string(),
        num(accounted),
        pct(accounted, c.cycles),
        "one cycle can be lost to two things at once".to_string(),
    ]);
    t.print();

    println!("\nwhat retired ({scope}, {} instructions)", num(c.instret));
    let mut t = Table::new(&["event", "count", "per 1k insn", "what it counts"]).left_align(3);
    for e in table.iter().filter(|e| !e.is_cycle) {
        t.row(&[
            e.name.clone(),
            num(c.event(&e.name)),
            per_k(c.event(&e.name), c.instret),
            e.help.clone(),
        ]);
    }
    t.print();
    if c.event("branch") > 0 {
        println!(
            "\nbranches: {} taken, {} mispredicted ({} of them)",
            pct(c.event("branch_taken"), c.event("branch")),
            num(c.event("branch_miss")),
            pct(c.event("branch_miss"), c.event("branch")),
        );
    }
}

/// The same counters across a suite: one row per program, one column per event
/// that ever fired. Wide, and the only way to see that an idea helped four
/// benchmarks and hurt six.
fn print_suite_events(root: &Path, first_col: &str, rows: &[(String, sim::Counters)]) {
    let table = sim::event_table(root);
    if table.is_empty() || rows.is_empty() {
        return;
    }
    // A column of zeroes says nothing and costs the width that a column with
    // something in it needs.
    let live: Vec<&sim::Event> =
        table.iter().filter(|e| rows.iter().any(|(_, c)| c.event(&e.name) > 0)).collect();
    let mut headers = vec![first_col.to_string(), "cycles".to_string(), "instret".to_string()];
    headers.extend(live.iter().map(|e| e.name.clone()));
    let mut t = Table::new(&headers.iter().map(|s| s.as_str()).collect::<Vec<_>>());
    for (name, c) in rows {
        let mut cells = vec![name.clone(), num(c.cycles), num(c.instret)];
        cells.extend(live.iter().map(|e| num(c.event(&e.name))));
        t.row(&cells);
    }
    println!("\nprobe counters:\n");
    t.print();
    let cycles: Vec<&str> = live.iter().filter(|e| e.is_cycle).map(|e| e.name.as_str()).collect();
    if !cycles.is_empty() {
        println!("\n{} are cycles lost; the rest are things that happened.", cycles.join(", "));
    }
}

// ---------------------------------------------------------------------------
// synth
// ---------------------------------------------------------------------------

type SynthMap = std::collections::BTreeMap<(String, String), synth::SynthResult>;

fn synth_all(
    root: &Path,
    cfg: &Config,
    picks: &[(&Core, &Variant)],
    tc: &toolchain::Toolchain,
    args: &Args,
) -> SynthMap {
    let Some(yosys) = tc.yosys.clone() else {
        eprintln!("cold: yosys not found, so area, frequency and energy are omitted");
        return SynthMap::new();
    };
    let n = jobs(args).min(picks.len().max(1));
    let queue = std::sync::Mutex::new(picks.to_vec());
    let results = std::sync::Mutex::new(SynthMap::new());

    std::thread::scope(|scope| {
        for _ in 0..n {
            scope.spawn(|| loop {
                let Some((core, variant)) = queue.lock().unwrap().pop() else { break };
                match synth::synth(&yosys, root, cfg, core, variant, args.force, args.verbose) {
                    Ok(r) => {
                        results
                            .lock()
                            .unwrap()
                            .insert((core.name.clone(), variant.name.clone()), r);
                    }
                    Err(e) => eprintln!("cold: {e}"),
                }
            });
        }
    });
    results.into_inner().unwrap()
}

fn cmd_synth(root: &Path, cfg: &Config, args: &Args) -> Result<bool, String> {
    let tc = toolchain::Toolchain::detect(&root.join("build/doctor"))?;
    if tc.yosys.is_none() {
        return Err("yosys is not installed; `cold synth` needs it".into());
    }
    let picks = select(cfg, args)?;
    let results = synth_all(root, cfg, &picks, &tc, args);

    // The square micron column only exists when someone put a library in
    // synth/lib, so the table grows a column rather than changing what an
    // existing one means.
    let lib = results.values().find_map(|s| s.library.clone());
    let mut cols: Vec<&str> = vec!["core/variant", "cells", "flops", "area (ge)"];
    if lib.is_some() {
        cols.push("area (um2)");
    }
    cols.extend(["depth", "est mhz", "ns/cycle"]);
    let mut t = Table::new(&cols);
    for (core, variant) in &picks {
        let key = (core.name.clone(), variant.name.clone());
        match results.get(&key) {
            Some(s) => {
                let mut row = vec![
                    format!("{}/{}", core.name, variant.name),
                    num(s.cells),
                    num(s.flops),
                    num(s.area_ge as u64),
                ];
                if lib.is_some() {
                    row.push(s.area_um2.map(|a| num(a as u64)).unwrap_or_else(|| "-".into()));
                }
                row.extend([
                    s.depth.to_string(),
                    format!("{:.0}", s.est_freq_mhz),
                    format!("{:.3}", s.ns_per_cycle()),
                ]);
                t.row(&row);
            }
            None => t.row(&[format!("{}/{}", core.name, variant.name), "failed".into()]),
        }
    }
    t.print();

    let unknown: Vec<String> = results
        .values()
        .flat_map(|s| s.unknown_cells.iter().cloned())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    if !unknown.is_empty() {
        println!(
            "\nnote: {} had no entry in [synth.gate_equivalents] and were estimated",
            unknown.join(", ")
        );
    }
    println!("\ngate equivalents come from cores.toml's table over yosys's generic gates.");
    match &lib {
        Some(l) => println!("square microns come from {l}."),
        None => println!("put a library in synth/lib (synth/fetch-liberty.sh) for real area."),
    }
    println!("depth is the longest topological path, a pessimistic proxy for the critical");
    println!("path; frequency is depth x cores.toml's ns_per_level.");
    Ok(results.len() == picks.len())
}

// ---------------------------------------------------------------------------
// compare -- the table this whole harness exists to print
// ---------------------------------------------------------------------------

fn cmd_compare(root: &Path, cfg: &Config, args: &Args) -> Result<bool, String> {
    let mut args2 = Args {
        command: "compare".into(),
        core: args.core.clone(),
        variants: args.variants.clone(),
        jobs: args.jobs,
        imem_latency: args.imem_latency,
        dmem_latency: args.dmem_latency,
        max_cycles: args.max_cycles,
        opt: args.opt.clone(),
        no_synth: args.no_synth,
        force: args.force,
        verbose: args.verbose,
        ..Default::default()
    };
    // `cold compare a b c` is shorthand for `-V a,b,c`.
    if !args.positional.is_empty() {
        args2.variants = Some(args.positional.join(","));
    }
    if args2.variants.is_none() {
        args2.variants = Some("all".into());
    }

    let tc = toolchain::Toolchain::detect(&root.join("build/doctor"))?;
    let picks = select(cfg, &args2)?;
    if picks.len() < 2 {
        return Err("compare wants at least two variants; try `cold compare base noforward`".into());
    }

    let sb =
        sim::SimBuilder { tc: &tc, root: root.to_path_buf(), trace: false, verbose: args2.verbose };
    let synths =
        if args2.no_synth { SynthMap::new() } else { synth_all(root, cfg, &picks, &tc, &args2) };

    // Every variant runs the same benchmarks. A benchmark that one variant
    // cannot run (an assembly test of the M extension on a core without one)
    // is dropped from the comparison entirely rather than left as a hole.
    let mut rows: Vec<(String, Vec<(String, report::Estimate)>)> = Vec::new();
    // Kept beside the estimates rather than inside them: the estimate is what
    // the table prints, these are what `--events` explains it with.
    let mut counters: Vec<(String, Vec<(String, sim::Counters)>)> = Vec::new();
    let mut common: Option<Vec<String>> = None;

    for (core, variant) in &picks {
        let bin = sb.build(core, variant)?;
        let built = build_sw(&tc, root, "bench", &variant.isa, &args2, &[], &core.cannot)?;
        if built.programs.is_empty() {
            return Err("no benchmarks in sw/bench".into());
        }
        let s = synths.get(&(core.name.clone(), variant.name.clone()));

        let mut per_prog = Vec::new();
        let mut per_prog_counters = Vec::new();
        for (prog, elf) in &built.programs {
            let mut o = run_options(cfg, &args2);
            o.json = Some(json_path(root, &args2, &core.name, &variant.name, "bench", &prog.name));
            let r = sim::run(&bin, elf, &core.name, &variant.name, &o, args2.verbose)?;
            let Some(rep) = r.report else {
                eprintln!(
                    "cold: {}/{} could not run {} (exit {})",
                    core.name, variant.name, prog.name, r.status
                );
                continue;
            };
            if r.status != 0 {
                eprintln!(
                    "cold: {}/{} failed {} (exit {}), leaving it out of the table",
                    core.name, variant.name, prog.name, r.status
                );
                continue;
            }
            per_prog.push((prog.name.clone(), report::estimate(rep.measured(), s, &cfg.energy)));
            per_prog_counters.push((prog.name.clone(), rep.measured().clone()));
        }

        let names: Vec<String> = per_prog.iter().map(|(n, _)| n.clone()).collect();
        common = Some(match common {
            None => names,
            Some(prev) => prev.into_iter().filter(|n| names.contains(n)).collect(),
        });
        rows.push((format!("{}/{}", core.name, variant.name), per_prog));
        counters.push((format!("{}/{}", core.name, variant.name), per_prog_counters));
    }

    let common = common.unwrap_or_default();
    if common.is_empty() {
        return Err("the selected variants have no benchmark in common".into());
    }

    // Geometric means, because a benchmark that runs for a million cycles must
    // not outvote one that runs for a thousand.
    let geo = |xs: &[f64]| -> f64 {
        let xs: Vec<f64> = xs.iter().copied().filter(|x| *x > 0.0).collect();
        if xs.is_empty() {
            return 0.0;
        }
        (xs.iter().map(|x| x.ln()).sum::<f64>() / xs.len() as f64).exp()
    };

    let mut summary = Vec::new();
    for (name, per_prog) in &rows {
        let pick = |f: &dyn Fn(&report::Estimate) -> Option<f64>| -> Vec<f64> {
            common
                .iter()
                .filter_map(|n| per_prog.iter().find(|(p, _)| p == n))
                .filter_map(|(_, e)| f(e))
                .collect()
        };
        let cycles = geo(&pick(&|e| Some(e.cycles as f64)));
        let ipc = geo(&pick(&|e| Some(e.ipc)));
        let time = geo(&pick(&|e| e.est_ns));
        let energy = geo(&pick(&|e| e.energy_nj));
        let area = per_prog.first().and_then(|(_, e)| e.area_ge).unwrap_or(0.0);
        let freq = per_prog.first().and_then(|(_, e)| e.freq_mhz).unwrap_or(0.0);
        summary.push((name.clone(), cycles, ipc, freq, time, area, energy));
    }

    let base = summary[0].clone();
    println!(
        "comparing {} on {} benchmark{}: {}",
        summary.len(),
        common.len(),
        if common.len() == 1 { "" } else { "s" },
        common.join(", ")
    );
    println!("(geometric means; every ratio is against {})\n", base.0);

    // Two "vs base" columns on purpose. The one next to cycles is what the
    // simulation counted; the one next to est time is what the silicon would
    // do. They disagree exactly when a variant bought cycles with a longer
    // critical path, which is the disagreement this harness exists to show.
    let mut t = Table::new(&[
        "core/variant",
        "cycles",
        "vs base",
        "ipc",
        "est mhz",
        "est time",
        "vs base",
        "area (ge)",
        "energy",
        "vs base",
    ]);
    for (i, (name, cycles, ipc, freq, time, area, energy)) in summary.iter().enumerate() {
        if i == 1 {
            // Everything below the rule is measured against everything above it.
            t.rule();
        }
        t.row(&[
            name.clone(),
            num(*cycles as u64),
            if i == 0 { "-".into() } else { ratio(*cycles, base.1) },
            format!("{ipc:.3}"),
            if *freq > 0.0 { format!("{freq:.0}") } else { "-".into() },
            if *time > 0.0 { si_time(*time) } else { "-".into() },
            if *time > 0.0 { ratio(*time, base.4) } else { "-".into() },
            if *area > 0.0 { num(*area as u64) } else { "-".into() },
            if *energy > 0.0 { si_energy(*energy) } else { "-".into() },
            if *energy > 0.0 { ratio(*energy, base.6) } else { "-".into() },
        ]);
    }
    t.print();

    println!("\nper benchmark, cycles:\n");
    let mut headers = vec!["core/variant".to_string()];
    headers.extend(common.iter().cloned());
    let hrefs: Vec<&str> = headers.iter().map(|s| s.as_str()).collect();
    let mut t2 = Table::new(&hrefs);
    for (name, per_prog) in &rows {
        let mut cells = vec![name.clone()];
        for n in &common {
            cells.push(
                per_prog
                    .iter()
                    .find(|(p, _)| p == n)
                    .map(|(_, e)| num(e.cycles))
                    .unwrap_or_else(|| "-".into()),
            );
        }
        t2.row(&cells);
    }
    t2.print();

    if args.events {
        // Totals over the benchmarks every variant ran, which is the only set
        // of numbers two variants can be compared on.
        let totals: Vec<(String, sim::Counters)> = counters
            .iter()
            .map(|(name, per_prog)| {
                let mut sum = sim::Counters::default();
                for n in &common {
                    if let Some((_, c)) = per_prog.iter().find(|(p, _)| p == n) {
                        sum.add(c);
                    }
                }
                (name.clone(), sum)
            })
            .collect();
        print_suite_events(root, "core/variant", &totals);
    }

    println!("\n{MODEL_FOOTNOTE}");
    println!(
        "a variant with fewer cycles is not automatically faster: read `est time`, which\n\
         multiplies cycles by the critical path the synthesis found."
    );
    Ok(true)
}

// ---------------------------------------------------------------------------
// run
// ---------------------------------------------------------------------------

fn cmd_run_one(root: &Path, cfg: &Config, args: &Args) -> Result<bool, String> {
    let program = args
        .positional
        .first()
        .ok_or("run wants a program: `cold run build/sw/rv32im/tests/hello.elf`")?;
    let elf = PathBuf::from(program);
    if !elf.is_file() {
        return Err(format!("{}: not a file", elf.display()));
    }

    let tc = toolchain::Toolchain::detect(&root.join("build/doctor"))?;
    let picks = select(cfg, args)?;
    let (core, variant) = *picks.first().ok_or("nothing selected")?;

    let sb = sim::SimBuilder {
        tc: &tc,
        root: root.to_path_buf(),
        trace: args.trace,
        verbose: args.verbose,
    };
    let bin = sb.build(core, variant)?;

    let mut o = run_options(cfg, args);
    o.quiet = false;
    o.vcd = args.vcd.clone();
    o.commit_log = args.commit_log.clone();
    o.json = Some(json_path(
        root,
        args,
        &core.name,
        &variant.name,
        "run",
        elf.file_stem().unwrap().to_string_lossy().as_ref(),
    ));

    let r = sim::run(&bin, &elf, &core.name, &variant.name, &o, args.verbose)?;
    print!("{}", r.stdout);
    eprint!("{}", r.stderr);
    if let Some(rep) = &r.report {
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
        if args.events {
            print_events(root, c, if rep.has_roi { "roi" } else { "whole program" });
        }
    }
    if let Some(p) = &o.vcd {
        eprintln!("waveform: {}", p.display());
    }
    if let Some(p) = &o.commit_log {
        eprintln!("commit log: {}", p.display());
    }
    Ok(r.status == 0)
}

// ---------------------------------------------------------------------------
// dis
// ---------------------------------------------------------------------------

/// Reading the disassembly is half of understanding why a variant took the
/// cycles it did, and finding the right objdump on a machine with four LLVMs
/// installed is exactly the sort of thing a harness should do for you.
fn cmd_dis(root: &Path, args: &Args) -> Result<bool, String> {
    let elf = args
        .positional
        .first()
        .ok_or("dis wants a program: `cold dis build/sw/rv32im/tests/hello.elf`")?;
    let tc = toolchain::Toolchain::detect(&root.join("build/doctor"))?;
    let objdump = tc.objdump.ok_or("no llvm-objdump or riscv objdump found; run `cold doctor`")?;
    let status = std::process::Command::new(&objdump)
        .args(["-d", "--no-show-raw-insn", "-M", "no-aliases"])
        .arg(elf)
        .status()
        .map_err(|e| format!("{objdump}: {e}"))?;
    Ok(status.success())
}
