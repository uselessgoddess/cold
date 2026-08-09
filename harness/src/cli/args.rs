use std::path::PathBuf;

#[derive(clap::Parser, Debug)]
#[command(name = "cold", about = "a harness for experimenting with CPU core ideas")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,

    #[command(flatten)]
    pub args: Args,
}

#[derive(clap::Args, Debug, Default, Clone)]
pub struct Args {
    /// which core (default: every core)
    #[arg(short = 'c', long = "core", global = true)]
    pub core: Option<String>,

    /// which variant, comma separated, or `all` (default: the one marked default = true)
    #[arg(short = 'V', long = "variant", global = true)]
    pub variants: Option<String>,

    /// how many simulators or syntheses at once
    #[arg(short = 'j', long = "jobs", global = true)]
    pub jobs: Option<usize>,

    /// cycles for an instruction fetch (default: cores.toml)
    #[arg(long = "imem-latency", global = true)]
    pub imem_latency: Option<u32>,

    /// cycles for a data access
    #[arg(long = "dmem-latency", global = true)]
    pub dmem_latency: Option<u32>,

    /// give up after this many cycles
    #[arg(long = "max-cycles", global = true)]
    pub max_cycles: Option<u64>,

    /// software optimisation level, e.g. O2, Os
    #[arg(long = "opt", global = true)]
    pub opt: Option<String>,

    /// build simulators with waveform support
    #[arg(long = "trace", global = true)]
    pub trace: bool,

    /// write a waveform (implies --trace, `run` only)
    #[arg(long = "vcd", global = true)]
    pub vcd: Option<PathBuf>,

    /// write a retired-instruction log (`run` only)
    #[arg(long = "commit-log", global = true)]
    pub commit_log: Option<PathBuf>,

    /// also write the raw JSON reports here
    #[arg(long = "json", global = true)]
    pub json_dir: Option<PathBuf>,

    /// also print the probe counters -- stalls, branches, mispredicts (bench, compare and run)
    #[arg(long = "events", global = true)]
    pub events: bool,

    /// skip the area/frequency/energy columns
    #[arg(long = "no-synth", global = true)]
    pub no_synth: bool,

    /// rebuild and re-synthesise even if nothing changed
    #[arg(short = 'f', long = "force", global = true)]
    pub force: bool,

    /// print every command
    #[arg(short = 'v', long = "verbose", global = true)]
    pub verbose: bool,
}

#[derive(clap::Subcommand, Debug)]
pub enum Command {
    /// check the toolchain and this repository's invariants
    Doctor,
    /// the cores and variants in cores.toml
    List,
    /// build the software and the simulators
    Build {
        /// programs to build
        names: Vec<String>,
    },
    /// run the test programs; the ISA conformance gate
    Test {
        /// programs to test
        names: Vec<String>,
    },
    /// run the benchmarks and report cycles, time and energy
    Bench {
        /// programs to bench
        names: Vec<String>,
    },
    /// map the design to gates and report area and depth
    Synth,
    /// one table, every metric, every variant side by side
    Compare {
        /// variants to compare
        variants: Vec<String>,
    },
    /// one program on one variant
    Run {
        /// the program to run
        program: String,
    },
    /// disassemble a built program
    Dis {
        /// the program to disassemble
        program: String,
    },
    /// remove build/
    Clean,
}
