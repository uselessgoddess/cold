use std::path::PathBuf;

use clap::{ArgAction, Args, Parser, Subcommand};

#[derive(Parser)]
#[command(name = "cold", version, disable_version_flag = true)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,

    #[command(flatten)]
    pub options: Options,

    /// print the version
    #[arg(long, action = ArgAction::Version)]
    version: Option<bool>,
}

#[derive(Args, Default)]
pub struct Options {
    /// which core (default: every core)
    #[arg(short, long, global = true)]
    pub core: Option<String>,

    /// which variant, repeatable or comma separated, or `all` (default: the one marked default)
    // `-V`, not `-v`: the letter clap derives from the name collides with
    // `--verbose`, and a release build resolves that collision by silently
    // dropping one of them -- so `cold test -V all` failed as an unexpected
    // argument, in CI and everywhere else that documents this flag.
    #[arg(short = 'V', long, global = true, value_delimiter = ',', value_name = "VARIANT")]
    pub variants: Vec<String>,

    /// how many simulators or syntheses at once
    #[arg(short, long, global = true)]
    pub jobs: Option<usize>,

    /// cycles for an instruction fetch (default: cores.toml)
    #[arg(long, global = true)]
    pub imem_latency: Option<u32>,

    /// cycles for a data access
    #[arg(long, global = true)]
    pub dmem_latency: Option<u32>,

    /// give up after this many cycles
    #[arg(long, global = true)]
    pub max_cycles: Option<u64>,

    /// software optimisation level
    #[arg(long, global = true, default_value = "O2")]
    pub opt: String,

    /// also write the raw JSON reports here
    #[arg(long = "json", global = true, value_name = "DIR")]
    pub json_dir: Option<PathBuf>,

    /// also print the probe counters -- stalls, branches, mispredicts
    #[arg(long, global = true)]
    pub events: bool,

    /// skip the area, frequency and energy columns
    #[arg(long, global = true)]
    pub no_synth: bool,

    /// rebuild and re-synthesise even if nothing changed
    #[arg(short, long, global = true)]
    pub force: bool,

    /// print every command
    #[arg(short, long, global = true)]
    pub verbose: bool,
}

#[derive(Subcommand)]
pub enum Command {
    /// check the toolchain and this repository's invariants
    Doctor,
    /// the cores and variants in cores.toml
    List,
    /// build the software and the simulators
    Build {
        /// programs to build (default: all of them)
        programs: Vec<String>,
    },
    /// run the test programs; the ISA conformance gate
    Test {
        /// programs to run (default: all of them)
        programs: Vec<String>,
    },
    /// run the benchmarks and report cycles, time and energy
    Bench {
        /// benchmarks to run (default: all of them)
        programs: Vec<String>,
    },
    /// map the design to gates and report area and depth
    Synth,
    /// place and route the design, and report what it costs as a chip
    Place {
        /// the clock to constrain against, in MHz (default: what `cold synth` predicts)
        #[arg(long, value_name = "MHZ")]
        clock: Option<f64>,

        /// percent of the core the cells should fill
        #[arg(long, value_name = "PCT")]
        utilization: Option<f64>,

        /// what global placement spreads cells to, 0 to 1 (default: the platform's)
        #[arg(long)]
        density: Option<f64>,

        /// route every wire for real, not just estimate it -- slow, and the only
        /// way to find out whether it fits
        #[arg(long)]
        route: bool,

        /// open the finished layout in OpenROAD's GUI instead of printing a table
        #[arg(long)]
        gui: bool,
    },
    /// one table, every metric, every variant side by side
    Compare {
        /// variants to compare (default: every variant of the selected core)
        variants: Vec<String>,
    },
    /// one program on one variant
    Run {
        /// the ELF to run
        program: PathBuf,

        /// write a waveform here, which needs a tracing simulator
        #[arg(long)]
        vcd: Option<PathBuf>,

        /// write a retired-instruction log here
        #[arg(long)]
        commit_log: Option<PathBuf>,
    },
    /// disassemble a built program
    Dis {
        /// the ELF to disassemble
        program: PathBuf,
    },
    /// remove build/
    Clean,
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::*;

    /// clap's own audit of the definition. A collision between two short names
    /// is a panic in a debug build and a silently missing flag in a release
    /// one, which is the shape the `-V` bug had: only CI ever saw it.
    #[test]
    fn the_options_do_not_collide() {
        Cli::command().debug_assert();
    }

    #[test]
    fn variants_are_capital_v_and_verbose_is_small() {
        let cli = Cli::parse_from(["cold", "synth", "-V", "base,slowmd", "-v"]);
        assert_eq!(cli.options.variants, ["base", "slowmd"]);
        assert!(cli.options.verbose);
    }
}
