use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::thread;

use cold::config::{Config, Core, Variant};
use cold::report::{self, Table};
use cold::sim::SimBuilder;
use cold::sw::SwBuilder;
use cold::{Result, Toolchain, sim, sw, synth, toolchain};

use crate::Args;

pub struct Harness {
    config: Config,
    args: Args,
    root: PathBuf,
}

impl Harness {
    pub fn load(args: Args) -> Result<Self> {
        let root = toolchain::find_root()?;
        let config = Config::load(&root.join("cores.toml"))?;
        Ok(Self { config, args, root })
    }

    fn select_cores(&self) -> Result<Vec<(&Core, &Variant)>> {
        cores::select(&self.config, &self.args)
    }

    fn sim_builder<'a>(&self, tc: &'a Toolchain) -> SimBuilder<'a> {
        let root = self.root.to_path_buf();
        SimBuilder { tc, root, trace: self.args.trace, verbose: self.args.verbose }
    }

    fn sw_builder<'a>(&self, tc: &'a Toolchain, isa: &str) -> SwBuilder<'a> {
        let opt = self.args.opt.clone().unwrap_or(String::from("O2"));
        SwBuilder::new(tc, &self.root, isa, &opt, self.args.verbose)
    }

    pub fn list(&self) {
        for core in &self.config.cores {
            println!("{}  {}", core.name, core.desc);
            let mut table =
                Table::new(&["variant", "isa", "parameters", "description"]).left_align_all();
            for v in &core.variants {
                let params = if v.params.is_empty() {
                    "-".to_string()
                } else {
                    v.params
                        .iter()
                        .map(|(k, val)| format!("{k}={val}"))
                        .collect::<Vec<_>>()
                        .join(" ")
                };
                let name = if v.default { format!("{} *", v.name) } else { v.name.clone() };
                table.row(&[name, v.isa.clone(), params, v.desc.clone()]);
            }
            table.print();
            println!("\n* the default; pass -V NAME or -V all to widen the selection");
        }
    }

    pub fn build(&self, names: &[String]) -> Result<bool> {
        let tc = &Toolchain::detect(&self.root.join("build/doctor"))?;
        let picks = self.select_cores()?;

        let mut isas: Vec<_> = picks.iter().map(|(_, v)| v.isa.clone()).collect();
        isas.sort();
        isas.dedup();
        for isa in &isas {
            for suite in ["tests", "bench"] {
                let sw = self.sw_builder(tc, isa);
                let progs = suite_programs(&self.root, suite)?;
                let built = build_sw(tc, sw, progs, names, &BTreeMap::new(), self.args.verbose)?;
                if !built.programs.is_empty() {
                    println!("sw  {isa:<6} {suite:<6} {} programs", built.programs.len());
                }
            }
        }

        let sb = self.sim_builder(tc);
        for (core, variant) in &picks {
            let bin = sb.build(core, variant)?;
            println!("sim {:<6} {:<10} {}", core.name, variant.name, bin.display());
        }
        Ok(true)
    }

    pub fn run_suite(&self, suite: &str, names: &[String]) -> Result<bool> {
        let tc = &Toolchain::detect(&self.root.join("build/doctor"))?;
        let picks = self.select_cores()?;
        let sb = self.sim_builder(tc);

        let want_synth = suite == "bench" && !self.args.no_synth;
        let synths = if want_synth {
            synth_all(&self.root, &self.config, &picks, &tc, &self.args)
        } else {
            Default::default()
        };

        let mut all_ok = true;
        let mut any = false;

        for (core, variant) in &picks {
            let built = build_sw(&tc, root, suite, &variant.isa, &core.cannot, self.args.verbose)?;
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
            )
            .into());
        }
        Ok(all_ok)
    }
}

#[derive(Default)]
struct Built {
    programs: Vec<(sw::Program, PathBuf)>,
    /// Programs this ISA cannot even assemble.
    skipped: Vec<sw::Program>,
    /// Programs the core declares it cannot pass, with the reason it gives.
    cannot: Vec<(sw::Program, String)>,
}

fn build_sw(
    tc: &Toolchain,
    sw: sw::SwBuilder,
    progs: Vec<sw::Program>,
    filter: &[String],
    cannot: &BTreeMap<String, String>,
    verbose: bool,
) -> Result<Built> {
    let mut built = Built::default();
    for prog in progs {
        if !filter.is_empty() && !filter.iter().any(|f| f == &prog.name) {
            continue;
        }
        if prog.needs.muldiv && !sw.isa.contains('m') {
            built.skipped.push(prog);
            continue;
        }
        if let Some(why) = cannot.get(&prog.name) {
            built.cannot.push((prog, why.clone()));
            continue;
        }
        let elf = sw.build(&prog)?;
        built.programs.push((prog, elf));
    }
    Ok(built)
}

fn suite_programs(root: &Path, suite: &str) -> Result<Vec<sw::Program>> {
    let mut progs = sw::discover(root, suite)?;
    if suite == "tests" {
        progs.extend(sw::riscv_tests(root)?);
    }
    if suite == "bench" {
        progs.extend(sw::coremark(root)?);
        progs.extend(sw::dhrystone(root)?);
        progs.extend(sw::embench(root)?);
    }
    Ok(progs)
}

fn synth_all(
    root: &Path,
    cfg: &Config,
    picks: &[(&Core, &Variant)],
    tc: &Toolchain,
    args: &Args,
) -> BTreeMap<(String, String), synth::SynthResult> {
    fn jobs(args: &Args) -> usize {
        args.jobs.unwrap_or_else(|| thread::available_parallelism().map(|n| n.get()).unwrap_or(4))
    }

    let Some(yosys) = tc.yosys.clone() else {
        eprintln!("cold: yosys not found, so area, frequency and energy are omitted");
        return BTreeMap::new();
    };
    let queue = Mutex::new(picks.to_vec());
    let results = Mutex::new(BTreeMap::new());

    thread::scope(|scope| {
        for _ in 0..jobs(args).min(picks.len().max(1)) {
            scope.spawn(|| {
                loop {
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
                }
            });
        }
    });

    results.into_inner().unwrap()
}

mod cores {
    use cold::config::{Config, Core, Variant};

    use super::{Args, Result};

    pub fn select<'a>(cfg: &'a Config, args: &Args) -> Result<Vec<(&'a Core, &'a Variant)>> {
        let cores = match &args.core {
            Some(name) => {
                vec![
                    cfg.core(name)
                        .ok_or_else(|| anyhow::anyhow!("no core named `{name}` in cores.toml"))?,
                ]
            }
            None => cfg.cores.iter().collect(),
        };
        if cores.is_empty() {
            return Err(anyhow::anyhow!("cores.toml lists no cores"));
        }

        let mut out = Vec::new();
        for core in cores {
            match args.variants.as_deref() {
                Some("all") => out.extend(core.variants.iter().map(|v| (core, v))),
                Some(list) => {
                    for name in list.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                        let v = core.variant(name).ok_or_else(|| {
                            anyhow::anyhow!(
                                "core `{}` has no variant `{name}`; try `cold list`",
                                core.name
                            )
                        })?;
                        out.push((core, v));
                    }
                }
                None => {
                    let v = core
                        .default_variant()
                        .ok_or_else(|| anyhow::anyhow!("core `{}` has no variants", core.name))?;
                    out.push((core, v));
                }
            }
        }
        Ok(out)
    }
}
