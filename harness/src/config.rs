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

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------
#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;

    fn load(text: &str) -> Result<Config, String> {
        let t = TempDir::new("cores");
        Config::load(&t.write("cores.toml", text))
    }

    #[test]
    fn a_config_with_no_sections_is_all_defaults() {
        let cfg = load("").expect("an empty cores.toml is valid");
        assert_eq!(cfg.defaults.mem_base, 0x8000_0000);
        assert_eq!(cfg.defaults.imem_latency, 1);
        assert_eq!(cfg.synth.ns_per_level, 0.045);
        assert_eq!(cfg.energy.pj_per_instret, 6.0);
        assert!(cfg.cores.is_empty());
    }

    #[test]
    fn a_section_overrides_only_what_it_names() {
        let cfg = load("[defaults]\nimem_latency = 3\n").expect("valid");
        assert_eq!(cfg.defaults.imem_latency, 3);
        assert_eq!(cfg.defaults.dmem_latency, 1, "the rest keep their defaults");
    }

    #[test]
    fn a_core_with_no_variants_is_rejected() {
        let err = load("[[core]]\nname = \"frost\"\ndir = \"rtl/frost\"\n")
            .expect_err("a core with nothing to build is a mistake");
        assert!(err.contains("no variants"), "{err}");
    }

    /// Two variants of one name would make `cold compare a a` mean two
    /// different things, and the second would silently never be selected.
    #[test]
    fn two_variants_of_the_same_name_are_rejected() {
        let err = load(
            "[[core]]\nname = \"frost\"\ndir = \"rtl/frost\"\n\
             [[core.variant]]\nname = \"base\"\n[[core.variant]]\nname = \"base\"\n",
        )
        .expect_err("duplicate names are a mistake");
        assert!(err.contains("two variants named `base`"), "{err}");
    }

    #[test]
    fn a_missing_file_says_which_file() {
        let t = TempDir::new("cores-missing");
        let err = Config::load(&t.path().join("cores.toml")).expect_err("no such file");
        assert!(err.contains("cores.toml"), "{err}");
    }

    const TWO: &str = r#"
        [[core]]
        name = "frost"
        dir = "rtl/frost"
        [[core.variant]]
        name = "slowmd"
        [[core.variant]]
        name = "base"
        default = true
        [[core.variant]]
        name = "nomuldiv"
        isa = "rv32i"
        params = { MULDIV = 0, MODE = "lazy" }
    "#;

    #[test]
    fn the_default_variant_is_the_one_that_says_so() {
        let cfg = load(TWO).expect("valid");
        let core = cfg.core("frost").expect("frost");
        assert_eq!(core.default_variant().expect("a default").name, "base");
        assert_eq!(core.variant("nomuldiv").expect("nomuldiv").name, "nomuldiv");
        assert!(core.variant("nosuch").is_none());
        assert!(cfg.core("nosuch").is_none());
    }

    #[test]
    fn without_a_default_the_first_variant_is_it() {
        let cfg = load(&TWO.replace("default = true", "")).expect("valid");
        assert_eq!(cfg.cores[0].default_variant().expect("a default").name, "slowmd");
    }

    /// A variant without the M extension cannot run an rv32im binary, so the
    /// ISA is per variant and everything else shares one build.
    #[test]
    fn the_isa_defaults_to_rv32im_and_a_variant_can_say_otherwise() {
        let cfg = load(TWO).expect("valid");
        let core = &cfg.cores[0];
        assert_eq!(core.variant("base").unwrap().isa, "rv32im");
        assert_eq!(core.variant("nomuldiv").unwrap().isa, "rv32i");
    }

    #[test]
    fn parameters_print_the_way_verilator_and_yosys_want_them() {
        let cfg = load(TWO).expect("valid");
        let params = &cfg.cores[0].variant("nomuldiv").unwrap().params;
        assert_eq!(params["MULDIV"].to_string(), "0");
        assert_eq!(params["MODE"].to_string(), "lazy");
    }

    #[test]
    fn a_core_is_every_sv_file_in_its_directory_sorted() {
        let t = TempDir::new("sources");
        t.write("rtl/frost/z_alu.sv", "");
        t.write("rtl/frost/a_core.sv", "");
        t.write("rtl/frost/notes.md", "");
        t.write("rtl/frost/cold_defs.svh", "");
        let cfg = load(TWO).expect("valid");
        let sources = cfg.cores[0].sources(t.path()).expect("reads the directory");
        let names: Vec<String> =
            sources.iter().map(|p| p.file_name().unwrap().to_string_lossy().into()).collect();
        // .svh is included by the .sv files, not compiled alongside them
        assert_eq!(names, ["a_core.sv", "z_alu.sv"]);
    }

    /// The repository's own cores.toml, which is the one every command reads.
    #[test]
    fn the_repositorys_cores_toml_is_valid() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("harness/..");
        let cfg = Config::load(&root.join("cores.toml")).expect("cores.toml loads");
        assert!(!cfg.cores.is_empty());
        for core in &cfg.cores {
            assert!(core.default_variant().is_some(), "{} has a default variant", core.name);
            assert!(root.join(&core.dir).is_dir(), "{} points at a directory", core.name);
        }
    }
}
