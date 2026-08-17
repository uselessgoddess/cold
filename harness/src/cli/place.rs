//! `cold place`: the table that comes from a layout rather than a model.
//!
//! `cold synth` and `cold place` answer the same two questions -- how big and
//! how fast -- from different distances. Synthesis counts cells and multiplies
//! logic depth by a constant from cores.toml; placement builds the thing and
//! measures it. Both are printed the same way, and the footer says which is
//! which, because a table that mixes measured and modelled numbers without
//! saying so is worse than either alone.

use anyhow::{Result, bail};
use cold::config::Design;
use cold::place::{self, Ask, PlaceResult};
use cold::report::{Table, num};
use rayon::prelude::*;

use super::harness::{Harness, label};

/// What `cold place` was asked for on the command line, before the parts that
/// come from cores.toml are filled in.
#[derive(Default)]
pub struct PlaceArgs {
    pub clock: Option<f64>,
    pub utilization: Option<f64>,
    pub density: Option<f64>,
    pub route: bool,
    pub gui: bool,
}

impl Harness {
    pub fn place(&self, args: &PlaceArgs) -> Result<bool> {
        let designs = self.designs()?;
        let openroad = self.openroad()?;

        // Placement starts from the mapped netlist, so synthesis happens first
        // whether or not it was asked for -- and it is cached, so asking twice
        // costs nothing.
        let yosys = self.yosys()?;
        let synths = self.synth_all(Some(&yosys), &designs)?;

        let results = self.place_all(&openroad, &designs, args, &synths)?;
        if args.gui {
            // One window, so one design: opening five layouts in five GUIs is
            // not what anyone meant by "look at the core".
            let Some(first) = designs.first().and_then(|&d| results.get(&label(d))) else {
                bail!("nothing was placed, so there is nothing to look at");
            };
            place::gui(&openroad, first, self.v())?;
            return Ok(true);
        }

        self.place_table(&designs, &results);
        Ok(results.len() == designs.len())
    }

    fn place_all(
        &self,
        openroad: &str,
        designs: &[Design],
        args: &PlaceArgs,
        synths: &super::harness::Synths,
    ) -> Result<std::collections::BTreeMap<String, PlaceResult>> {
        let jobs = self.options.jobs.unwrap_or(0);
        let pool = rayon::ThreadPoolBuilder::new().num_threads(jobs).build()?;
        Ok(pool.install(|| {
            designs
                .par_iter()
                .filter_map(|&design| {
                    let (core, variant) = design;
                    let name = label(design);
                    let Some(synth) = synths.get(&name) else {
                        eprintln!("cold: {name} was not synthesised, so it cannot be placed");
                        return None;
                    };
                    let ask = self.ask(args, synth);
                    let placed = place::place(
                        openroad,
                        &self.root,
                        core,
                        variant,
                        synth,
                        ask,
                        self.options.force,
                        self.v(),
                    );
                    match placed {
                        Ok(result) => Some((name, result)),
                        Err(e) => {
                            eprintln!("cold: {e}");
                            None
                        }
                    }
                })
                .collect()
        }))
    }

    /// The clock the design is constrained against. A flag if there was one;
    /// otherwise what synthesis predicted, which is the frequency someone would
    /// have typed anyway, and keeps the target in the region where trading the
    /// slack for a period is meaningful.
    fn ask(&self, args: &PlaceArgs, synth: &cold::synth::SynthResult) -> Ask {
        let cfg = &self.config.place;
        let clock = args.clock.unwrap_or(synth.est_freq_mhz).max(1.0);
        Ask {
            clock_mhz: clock,
            utilization: args.utilization.unwrap_or(cfg.utilization),
            aspect_ratio: cfg.aspect_ratio,
            core_space: cfg.core_space,
            density: args.density.unwrap_or(cfg.density),
            io_delay_pct: cfg.io_delay_pct,
            route: args.route,
        }
    }

    fn place_table(
        &self,
        designs: &[Design],
        results: &std::collections::BTreeMap<String, PlaceResult>,
    ) {
        let columns = [
            "core/variant",
            "die (um2)",
            "cells (um2)",
            "cells",
            "util",
            "target mhz",
            "wns (ns)",
            "fmax mhz",
            "power (mW)",
        ];
        let mut table = Table::new(&columns);
        for &design in designs {
            let Some(p) = results.get(&label(design)) else {
                table.row(&[label(design), "failed".into()]);
                continue;
            };
            table.row(&[
                label(design),
                num(p.die_um2 as u64),
                num(p.cell_um2 as u64),
                num(p.cells),
                format!("{:.0}%", p.utilization() * 100.0),
                format!("{:.0}", p.ask.clock_mhz),
                format!("{:.3}", p.wns_ns),
                format!("{:.0}", p.fmax_mhz()),
                format!("{:.1}", p.power_w.total * 1000.0),
            ]);
        }
        table.print();

        let any = results.values().next();
        if let Some(p) = any {
            println!("\nplaced on {} with {}.", p.platform, p.library);
        }
        println!("die, cell area and cell count are measured on the layout; the cells include");
        println!("the clock tree and the buffers repair_design added, which the netlist did not");
        println!("have. wns is OpenSTA over placement and global-route parasitics against the");
        println!("target clock, and fmax is the target less that slack -- one iteration, not a");
        println!("search. power is estimated at a default switching activity, not from a run.");
        if let Some(p) = any {
            println!("\nlook at it with `cold place --gui`, or open {}.", p.def.display());
        }
        let missed: Vec<String> = results
            .values()
            .filter(|p| !p.met_timing())
            .map(|p| format!("{}/{}", p.core, p.variant))
            .collect();
        if !missed.is_empty() {
            println!(
                "\nnote: {} missed the target clock; fmax is what they did reach.",
                missed.join(", ")
            );
        }
    }
}
