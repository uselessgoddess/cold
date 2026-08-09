mod cli;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use cli::{Args, Harness, Cli, args, harness};
use cold::Result;
use cold::prelude::*;

fn main() -> Result<()> {
    use args::{Args, Command};
    use clap::Parser as _;

    let Cli { command, args } = Cli::parse();
    
    let harness = Harnes

    let result = match command {
        Command::Doctor => Ok(doctor::run(&root, &cfg)),
        Command::List => {
            harness::list(&cfg);
            Ok(true)
        }
        Command::Clean => {
            let build = root.join("build");
            if build.exists() {
                fs::remove_dir_all(&build)?;
                println!("removed {}", build.display());
            }
            Ok(true)
        }
        Command::Build { names } => harness::build(&root, &cfg, &args, &names),
        Command::Test { names } => harness::run_suite(&root, &cfg, &args, "tests", &names),
        Command::Bench { names } => harness::run_suite(&root, &cfg, &args, "bench", &names),
        Command::Synth => cmd_synth(&root, &cfg, &args),
        Command::Compare { variants } => cmd_compare(&root, &cfg, &args),
        Command::Run { program } => cmd_run_one(&root, &cfg, &args),
        Command::Dis { program } => cmd_dis(&root, &args),
    }?;

    Ok(())
}

// ---------------------------------------------------------------------------
// Selection
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// list
// ---------------------------------------------------------------------------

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

// ---------------------------------------------------------------------------
// test / bench
// ---------------------------------------------------------------------------

fn run_options(cfg: &Config, args: &Cli) -> sim::RunOptions {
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
    args: &Cli,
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
    args: &Cli,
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
    args: &Cli,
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
        if of == 0 { "-".to_string() } else { format!("{:.1}%", v as f64 * 100.0 / of as f64) }
    };
    let per_k = |v: u64, of: u64| {
        if of == 0 { "-".to_string() } else { format!("{:.1}", v as f64 * 1000.0 / of as f64) }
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

fn cmd_synth(root: &Path, cfg: &Config, args: &Cli) -> Result<bool, String> {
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

fn cmd_compare(root: &Path, cfg: &Config, args: &Cli) -> Result<bool, String> {
    let mut args2 = Cli {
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

fn cmd_run_one(root: &Path, cfg: &Config, args: &Cli) -> Result<bool, String> {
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
fn cmd_dis(root: &Path, args: &Cli) -> Result<bool, String> {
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
