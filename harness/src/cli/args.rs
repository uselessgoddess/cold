//! What the command line says, and nothing about what to do with it.
//!
//! Every option is global: `cold -V all bench` and `cold bench -V all` are the
//! same sentence, and a person typing the second one after the first should not
//! have to find out which order this particular harness wanted.

use std::path::PathBuf;

use clap::{ArgAction, Args, Parser, Subcommand};

#[derive(Parser)]
#[command(
    name = "cold",
    version,
    about = "a harness for experimenting with CPU core ideas",
    // `-V` has meant a variant here since before it could mean anything else,
    // and every line in the CI and the README says so.
    disable_version_flag = true
)]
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
    #[arg(
        short = 'V',
        long = "variant",
        global = true,
        value_delimiter = ',',
        value_name = "VARIANT"
    )]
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

// ---------------------------------------------------------------------------
// Tests
//
// What is worth pinning here is the grammar, not clap: that a global really is
// global, that `-V` still means a variant, and that a list splits where a
// person expects it to. `debug_assert` is the one that earns its place -- clap
// checks the whole command for contradictions, and it does it at test time
// instead of the first time someone runs the binary.
// ---------------------------------------------------------------------------
#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::*;

    fn parse(args: &[&str]) -> Cli {
        Cli::try_parse_from(args).unwrap()
    }

    #[test]
    fn the_command_is_self_consistent() {
        Cli::command().debug_assert();
    }

    /// `-V` is a variant, not a version. Every line of the CI says so.
    #[test]
    fn short_v_selects_variants() {
        assert_eq!(parse(&["cold", "test", "-V", "base"]).options.variants, ["base"]);
    }

    #[test]
    fn an_option_reads_the_same_on_either_side_of_the_command() {
        let before = parse(&["cold", "-V", "all", "bench"]).options;
        let after = parse(&["cold", "bench", "-V", "all"]).options;
        assert_eq!(before.variants, after.variants);
    }

    #[test]
    fn variants_split_on_commas_and_accumulate() {
        let o = parse(&["cold", "bench", "-V", "base,slowmd", "-V", "nomuldiv"]).options;
        assert_eq!(o.variants, ["base", "slowmd", "nomuldiv"]);
    }

    #[test]
    fn programs_after_a_command_are_the_programs_to_run() {
        let Command::Test { programs } = parse(&["cold", "test", "hello", "shift"]).command else {
            panic!("test parsed as another command");
        };
        assert_eq!(programs, ["hello", "shift"]);
    }

    /// A waveform is a property of one run, so it is not offered anywhere it
    /// could not be honoured.
    #[test]
    fn only_run_takes_a_waveform() {
        assert!(Cli::try_parse_from(["cold", "run", "a.elf", "--vcd", "a.vcd"]).is_ok());
        assert!(Cli::try_parse_from(["cold", "bench", "--vcd", "a.vcd"]).is_err());
    }

    #[test]
    fn a_command_is_required() {
        assert!(Cli::try_parse_from(["cold"]).is_err());
    }

    #[test]
    fn optimisation_defaults_to_o2() {
        assert_eq!(parse(&["cold", "bench"]).options.opt, "O2");
    }
}
