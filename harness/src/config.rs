//! cores.toml: the list of designs, their variants, and the two models the
//! harness uses to turn counted cycles into estimated seconds and joules.

use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub defaults: Defaults,
    #[serde(default)]
    pub synth: Synth,
    #[serde(default)]
    pub energy: Energy,
    #[serde(default, rename = "core")]
    pub cores: Vec<Core>,
}

#[derive(Debug, Deserialize)]
#[serde(default)]
pub struct Defaults {
    pub mem_base: u64,
    pub mem_size: u64,
    pub max_cycles: u64,
    pub imem_latency: u32,
    pub dmem_latency: u32,
}

impl Default for Defaults {
    fn default() -> Self {
        Defaults {
            mem_base: 0x8000_0000,
            mem_size: 16 << 20,
            max_cycles: 200_000_000,
            imem_latency: 1,
            dmem_latency: 1,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(default)]
pub struct Synth {
    pub ns_per_level: f64,
    pub gate_equivalents: BTreeMap<String, f64>,
}

impl Default for Synth {
    fn default() -> Self {
        Synth { ns_per_level: 0.045, gate_equivalents: BTreeMap::new() }
    }
}

#[derive(Debug, Deserialize)]
#[serde(default)]
pub struct Energy {
    pub pj_per_kge_cycle: f64,
    pub pj_per_instret: f64,
    pub pj_per_imem_req: f64,
    pub pj_per_dmem_req: f64,
    pub pj_per_mul: f64,
    pub pj_per_div: f64,
    pub pj_per_flush: f64,
}

impl Default for Energy {
    fn default() -> Self {
        Energy {
            pj_per_kge_cycle: 0.6,
            pj_per_instret: 6.0,
            pj_per_imem_req: 12.0,
            pj_per_dmem_req: 15.0,
            pj_per_mul: 5.0,
            pj_per_div: 2.0,
            pj_per_flush: 3.0,
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct Core {
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub dir: String,
    /// Tests this core is known not to pass, and why, as `name = "reason"`.
    ///
    /// The RISC-V spec lets an implementation trap on a misaligned access, so
    /// a test that insists on one is not a bug in the core -- but it is not a
    /// pass either, and quietly dropping it from the list would be the kind of
    /// lie a harness exists to prevent. Declaring it here makes the omission
    /// something you have to write down and something the table then prints.
    #[serde(default)]
    pub cannot: BTreeMap<String, String>,
    #[serde(default, rename = "variant")]
    pub variants: Vec<Variant>,
}

#[derive(Debug, Deserialize)]
pub struct Variant {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub default: bool,
    /// Parameter overrides handed to Verilator as -G and to yosys as chparam.
    #[serde(default)]
    pub params: BTreeMap<String, Param>,
    /// The ISA the software must be built for. A variant without the M
    /// extension cannot run an rv32im binary, so it gets its own build.
    #[serde(default = "default_isa")]
    pub isa: String,
}

fn default_isa() -> String {
    "rv32im".to_string()
}

/// A parameter value. Integers cover every knob frost has; strings are here so
/// that a core can take a mode name or a hex literal without a schema change.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum Param {
    Int(i64),
    Str(String),
}

impl std::fmt::Display for Param {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Param::Int(v) => write!(f, "{v}"),
            Param::Str(s) => write!(f, "{s}"),
        }
    }
}

impl Core {
    /// Every .sv file in the core's directory, sorted so that a rebuild with
    /// unchanged sources produces byte-identical commands.
    pub fn sources(&self, root: &Path) -> std::io::Result<Vec<PathBuf>> {
        let dir = root.join(&self.dir);
        let mut out: Vec<PathBuf> = std::fs::read_dir(&dir)?
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| p.extension().map(|x| x == "sv").unwrap_or(false))
            .collect();
        out.sort();
        Ok(out)
    }

    pub fn variant(&self, name: &str) -> Option<&Variant> {
        self.variants.iter().find(|v| v.name == name)
    }

    pub fn default_variant(&self) -> Option<&Variant> {
        self.variants.iter().find(|v| v.default).or_else(|| self.variants.first())
    }
}

impl Config {
    pub fn load(path: &Path) -> Result<Config, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let cfg: Config = toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;

        for core in &cfg.cores {
            if core.variants.is_empty() {
                return Err(format!("core `{}` has no variants", core.name));
            }
            let mut seen = std::collections::BTreeSet::new();
            for v in &core.variants {
                if !seen.insert(&v.name) {
                    return Err(format!(
                        "core `{}` has two variants named `{}`",
                        core.name, v.name
                    ));
                }
            }
        }
        Ok(cfg)
    }

    pub fn core(&self, name: &str) -> Option<&Core> {
        self.cores.iter().find(|c| c.name == name)
    }
}
