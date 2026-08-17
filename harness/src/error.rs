//! Everything the library can refuse to do.
//!
//! One enum, because there is one program. A caller that wants to react to a
//! particular refusal -- a missing suite, a core that is not in cores.toml --
//! matches on it; a caller that only wants to say what went wrong prints it.
//! Every variant carries the path, the tool or the core it is about: "No such
//! file or directory" without the file is the message this harness exists to
//! stop printing.

use std::path::PathBuf;

use crate::toolchain::Probe;

pub type Result<T, E = Error> = std::result::Result<T, E>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{}: {source}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("{}: {source}", path.display())]
    Toml {
        path: PathBuf,
        #[source]
        source: toml::de::Error,
    },

    #[error("{}: {source}", path.display())]
    Json {
        path: PathBuf,
        #[source]
        source: json::Error,
    },

    /// A tool that would not start. Distinct from one that started and said no,
    /// because the answer is "install it", not "read the log".
    #[error("{tool}: {source}")]
    Spawn {
        tool: String,
        #[source]
        source: std::io::Error,
    },

    /// A tool that ran and refused. The command is printed the way you would
    /// type it, so the next step is to paste it into a shell.
    #[error("{command}\n{output}")]
    Failed { command: String, output: String },

    #[error("missing tools:\n{}\n\nrun `cold doctor` for the full picture", list(.0))]
    MissingTools(Vec<Probe>),

    #[error("cores.toml not found in this directory or any parent")]
    NoRepository,

    #[error("cores.toml lists no cores")]
    NoCores,

    #[error("no core named `{0}` in cores.toml; try `cold list`")]
    NoSuchCore(String),

    #[error("core `{core}` has no variants")]
    NoVariants { core: String },

    #[error("core `{core}` has no variant `{variant}`; try `cold list`")]
    NoSuchVariant { core: String, variant: String },

    #[error("core `{core}` has two variants named `{variant}`")]
    DuplicateVariant { core: String, variant: String },

    #[error("core `{core}` has no .sv files in {dir}")]
    NoSources { core: String, dir: String },

    #[error("{}: cannot read the index of COLD_EV_{name}", path.display())]
    BadEventIndex { path: PathBuf, name: String },

    #[error("yosys failed for {core}/{variant}; see {}", log.display())]
    Yosys { core: String, variant: String, log: PathBuf },

    #[error("yosys produced no statistics for cold_top; see the log")]
    NoStatistics,

    #[error("synth/lib holds a liberty file but yosys reported no chip area; see the log")]
    NoChipArea,

    /// Placement needs cells with a size, so it needs the library synthesis
    /// mapped to. Without one there is a netlist of yosys's own gates, which
    /// no process has ever manufactured.
    #[error(
        "synth/lib holds no liberty file; `cold place` needs one\n\nrun `synth/fetch-platform.sh nangate45`"
    )]
    NoLiberty,

    #[error(
        "no platform in synth/platforms.toml is built from `{library}`\n\nthe libraries it knows: {known}"
    )]
    UnknownPlatform { library: String, known: String },

    #[error(
        "platform `{platform}` is missing files:\n{missing}\n\nrun `synth/fetch-platform.sh {platform}`"
    )]
    PlatformFiles { platform: String, missing: String },

    #[error("no netlist for {core}/{variant}; run `cold synth` first")]
    NoNetlist { core: String, variant: String },

    #[error("openroad failed for {core}/{variant}; see {}", log.display())]
    OpenRoad { core: String, variant: String, log: PathBuf },

    #[error("openroad produced no floorplan; see the log")]
    NoLayout,
}

fn list(probes: &[Probe]) -> String {
    probes.iter().map(|p| format!("  {:<18} {}", p.tool, p.note)).collect::<Vec<_>>().join("\n")
}
