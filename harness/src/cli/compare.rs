//! `cold compare`: the table this whole harness exists to print.
//!
//! Every variant runs the same benchmarks and the numbers are put side by side,
//! each one as a ratio against the first variant named. The two "vs base"
//! columns are there on purpose: the one next to cycles is what the simulation
//! counted, the one next to est time is what the silicon would do, and they
//! disagree exactly when a variant bought cycles with a longer critical path.

use std::path::Path;

use anyhow::{Result, bail};
use cold::Toolchain;
use cold::config::Design;
use cold::report::{self, Estimate, MODEL_FOOTNOTE, Table, num, ratio, si_energy, si_time};
use cold::sim::{self, Counters};
use cold::synth::SynthResult;

use super::events;
use super::harness::{Harness, Suite, Synths, label};

/// What one variant did on every benchmark it managed to run.
struct Runs {
    design: String,
    estimates: Vec<(String, Estimate)>,
    /// Beside the estimates rather than inside them: the estimate is what the
    /// table prints, these are what `--events` explains it with.
    counters: Vec<(String, Counters)>,
}

impl Runs {
    fn estimate(&self, program: &str) -> Option<&Estimate> {
        self.estimates.iter().find(|(name, _)| name == program).map(|(_, e)| e)
    }

    fn counters(&self, program: &str) -> Option<&Counters> {
        self.counters.iter().find(|(name, _)| name == program).map(|(_, c)| c)
    }

    /// The one row of the summary table, over the benchmarks every variant ran.
    fn summarise(&self, common: &[String]) -> Summary {
        let over = |f: fn(&Estimate) -> Option<f64>| {
            geomean(common.iter().filter_map(|n| self.estimate(n)).filter_map(f))
        };
        // Area and frequency belong to the design, not to a benchmark, so any
        // one of the estimates carries the same pair.
        let first = self.estimates.first().map(|(_, e)| e);
        Summary {
            design: self.design.clone(),
            cycles: over(|e| Some(e.cycles as f64)),
            ipc: over(|e| Some(e.ipc)),
            est_ns: over(|e| e.est_ns),
            energy_nj: over(|e| e.energy_nj),
            area_ge: first.and_then(|e| e.area_ge).unwrap_or(0.0),
            freq_mhz: first.and_then(|e| e.freq_mhz).unwrap_or(0.0),
        }
    }
}

struct Summary {
    design: String,
    cycles: f64,
    ipc: f64,
    est_ns: f64,
    energy_nj: f64,
    area_ge: f64,
    freq_mhz: f64,
}

/// Geometric, because a benchmark that runs for a million cycles must not
/// outvote one that runs for a thousand.
fn geomean(values: impl Iterator<Item = f64>) -> f64 {
    let logs: Vec<f64> = values.filter(|v| *v > 0.0).map(f64::ln).collect();
    if logs.is_empty() {
        return 0.0;
    }
    (logs.iter().sum::<f64>() / logs.len() as f64).exp()
}

/// A number that is only meaningful when something produced it.
fn or_dash(value: f64, show: impl Fn(f64) -> String) -> String {
    if value > 0.0 { show(value) } else { "-".into() }
}

impl Harness {
    pub fn compare(&self, named: &[String]) -> Result<bool> {
        // `cold compare a b c` is the same request as `-V a,b,c`, and with
        // neither the answer is every variant there is: a comparison of one
        // variant with itself is not a comparison.
        let all = [String::from("all")];
        let variants = match (named, &self.options.variants[..]) {
            ([], []) => &all[..],
            ([], chosen) => chosen,
            (named, _) => named,
        };
        let designs = self.cfg.select(self.options.core.as_deref(), variants)?;
        if designs.len() < 2 {
            bail!("compare wants at least two variants; try `cold compare base noforward`");
        }

        let tc = self.toolchain()?;
        let synths =
            if self.options.no_synth { Synths::new() } else { self.synth_all(&tc, &designs)? };
        let sims = self.simulators(&tc, false);

        let mut runs = Vec::new();
        for &design in &designs {
            let sim = sims.build(design.0, design.1)?;
            runs.push(self.bench_all(&tc, design, &sim, synths.get(&label(design)))?);
        }

        // A benchmark one variant could not run is left out of the comparison
        // entirely rather than left as a hole: the summary is a mean, and a
        // mean over different sets of programs compares nothing.
        let common: Vec<String> = runs[0]
            .estimates
            .iter()
            .map(|(name, _)| name.clone())
            .filter(|name| runs.iter().all(|r| r.estimate(name).is_some()))
            .collect();
        if common.is_empty() {
            bail!("the selected variants have no benchmark in common");
        }

        let summaries: Vec<Summary> = runs.iter().map(|r| r.summarise(&common)).collect();
        let base = &summaries[0];
        println!(
            "comparing {} on {} benchmark{}: {}",
            summaries.len(),
            common.len(),
            if common.len() == 1 { "" } else { "s" },
            common.join(", ")
        );
        println!("(geometric means; every ratio is against {})\n", base.design);

        let mut table = Table::new(&[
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
        for (i, s) in summaries.iter().enumerate() {
            if i == 1 {
                // Everything below the rule is measured against everything above.
                table.rule();
            }
            table.row(&[
                s.design.clone(),
                num(s.cycles as u64),
                if i == 0 { "-".into() } else { ratio(s.cycles, base.cycles) },
                format!("{:.3}", s.ipc),
                or_dash(s.freq_mhz, |f| format!("{f:.0}")),
                or_dash(s.est_ns, si_time),
                or_dash(s.est_ns, |t| ratio(t, base.est_ns)),
                or_dash(s.area_ge, |a| num(a as u64)),
                or_dash(s.energy_nj, si_energy),
                or_dash(s.energy_nj, |e| ratio(e, base.energy_nj)),
            ]);
        }
        table.print();

        println!("\nper benchmark, cycles:\n");
        let mut headers = vec!["core/variant"];
        headers.extend(common.iter().map(String::as_str));
        let mut table = Table::new(&headers);
        for r in &runs {
            let mut cells = vec![r.design.clone()];
            cells
                .extend(common.iter().map(|n| r.estimate(n).map_or("-".into(), |e| num(e.cycles))));
            table.row(&cells);
        }
        table.print();

        if self.options.events {
            // Totals over the benchmarks every variant ran, which is the only
            // set of numbers two variants can be compared on.
            let totals: Vec<(String, Counters)> = runs
                .iter()
                .map(|r| {
                    let mut sum = Counters::default();
                    common.iter().filter_map(|n| r.counters(n)).for_each(|c| sum.add(c));
                    (r.design.clone(), sum)
                })
                .collect();
            events::table(&self.root, "core/variant", &totals);
        }

        println!("\n{MODEL_FOOTNOTE}");
        println!(
            "a variant with fewer cycles is not automatically faster: read `est time`, which\n\
             multiplies cycles by the critical path the synthesis found."
        );
        Ok(true)
    }

    /// Every benchmark on one variant. A program that would not run is reported
    /// and dropped, because a table is a worse place to find out than a line of
    /// stderr is.
    fn bench_all(
        &self,
        tc: &Toolchain,
        design: Design,
        sim: &Path,
        synth: Option<&SynthResult>,
    ) -> Result<Runs> {
        let (core, variant) = design;
        let built = self.compile(tc, &variant.isa, &core.cannot, Suite::Bench, &[])?;
        if built.programs.is_empty() {
            bail!("no benchmarks in sw/bench");
        }

        let mut runs = Runs { design: label(design), estimates: Vec::new(), counters: Vec::new() };
        for (program, elf) in &built.programs {
            let name = &program.name;
            let mut o = self.run_options();
            o.json = Some(self.json_path(design, Suite::Bench.dir(), name));
            let run = sim::run(sim, elf, &core.name, &variant.name, &o, self.v())?;
            match &run.report {
                Some(rep) if run.status == 0 => {
                    let counters = rep.measured();
                    let estimate = report::estimate(counters, synth, &self.cfg.energy);
                    runs.estimates.push((name.clone(), estimate));
                    runs.counters.push((name.clone(), counters.clone()));
                }
                Some(_) => eprintln!(
                    "cold: {} failed {name} (exit {}), leaving it out of the table",
                    runs.design, run.status
                ),
                None => {
                    eprintln!("cold: {} could not run {name} (exit {})", runs.design, run.status)
                }
            }
        }
        Ok(runs)
    }
}
