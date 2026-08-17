//! cores.toml: the list of designs, their variants, and the two models the
//! harness uses to turn counted cycles into estimated seconds and joules.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::{Error, Result, fs};

#[derive(Debug, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub defaults: Defaults,
    #[serde(default)]
    pub synth: Synth,
    #[serde(default)]
    pub place: Place,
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

/// What the floorplan asks for before OpenROAD finds out what it can give.
/// The names a process fixes -- sites, layers, tie cells -- are in
/// synth/platforms.toml; what is here is a choice, and every one of them can be
/// overridden on the command line for one run.
#[derive(Debug, Deserialize)]
#[serde(default)]
pub struct Place {
    /// Percent of the core the cells are asked to fill. Low enough that the
    /// router has room; the design area is measured either way, so this decides
    /// how big the die is, not how big the design is.
    pub utilization: f64,
    /// Core width over height.
    pub aspect_ratio: f64,
    /// Microns between the core and the die edge, where the pins go.
    pub core_space: f64,
    /// What global placement spreads cells to. Zero means "whatever the
    /// platform says", which is the only value that is right for both a 45nm
    /// library and a 130nm one.
    pub density: f64,
    /// The share of the clock period an input is already late by, and an output
    /// must arrive before, so that the paths through the pins are constrained
    /// like paths in a real chip rather than left free.
    pub io_delay_pct: f64,
}

impl Default for Place {
    fn default() -> Self {
        Place {
            utilization: 40.0,
            aspect_ratio: 1.0,
            core_space: 2.0,
            density: 0.0,
            io_delay_pct: 20.0,
        }
    }
}

/// Program name -> the reason a core gives for not passing it.
pub type Cannot = BTreeMap<String, String>;

#[derive(Debug, Deserialize)]
pub struct Core {
    pub name: String,
    #[serde(default)]
    pub desc: String,
    pub dir: String,
    /// Tests this core is known not to pass, and why, as `name = "reason"`.
    ///
    /// The RISC-V spec lets an implementation trap on a misaligned access, so
    /// a test that insists on one is not a bug in the core -- but it is not a
    /// pass either, and quietly dropping it from the list would be the kind of
    /// lie a harness exists to prevent. Declaring it here makes the omission
    /// something you have to write down and something the table then prints.
    #[serde(default)]
    pub cannot: Cannot,
    #[serde(default, rename = "variant")]
    pub variants: Vec<Variant>,
}

#[derive(Debug, Deserialize)]
pub struct Variant {
    pub name: String,
    #[serde(default)]
    pub desc: String,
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
    pub fn sources(&self, root: &Path) -> Result<Vec<PathBuf>> {
        let entries = fs::entries(&root.join(&self.dir))?;
        Ok(entries.into_iter().filter(|p| p.extension().is_some_and(|x| x == "sv")).collect())
    }

    pub fn variant(&self, name: &str) -> Option<&Variant> {
        self.variants.iter().find(|v| v.name == name)
    }

    pub fn default_variant(&self) -> Option<&Variant> {
        self.variants.iter().find(|v| v.default).or_else(|| self.variants.first())
    }

    /// The variants a command was asked for: the named ones, every one for
    /// `all`, or the default when the command line said nothing.
    pub fn pick(&self, names: &[String]) -> Result<Vec<&Variant>> {
        if names.iter().any(|n| n == "all") {
            return Ok(self.variants.iter().collect());
        }
        if names.is_empty() {
            let default = self
                .default_variant()
                .ok_or_else(|| Error::NoVariants { core: self.name.clone() })?;
            return Ok(vec![default]);
        }
        names
            .iter()
            .map(|n| {
                self.variant(n).ok_or_else(|| Error::NoSuchVariant {
                    core: self.name.clone(),
                    variant: n.clone(),
                })
            })
            .collect()
    }
}

impl Config {
    pub fn load(path: &Path) -> Result<Config> {
        let cfg: Config = fs::read_toml(path)?;

        for core in &cfg.cores {
            if core.variants.is_empty() {
                return Err(Error::NoVariants { core: core.name.clone() });
            }
            let mut seen = std::collections::BTreeSet::new();
            for variant in &core.variants {
                if !seen.insert(&variant.name) {
                    return Err(Error::DuplicateVariant {
                        core: core.name.clone(),
                        variant: variant.name.clone(),
                    });
                }
            }
        }
        Ok(cfg)
    }

    pub fn core(&self, name: &str) -> Option<&Core> {
        self.cores.iter().find(|c| c.name == name)
    }

    /// The designs a command works on: one core or every core, each crossed
    /// with the variants asked for.
    pub fn select(&self, core: Option<&str>, variants: &[String]) -> Result<Vec<Design<'_>>> {
        let cores = match core {
            Some(name) => vec![self.core(name).ok_or_else(|| Error::NoSuchCore(name.into()))?],
            None if self.cores.is_empty() => return Err(Error::NoCores),
            None => self.cores.iter().collect(),
        };
        let mut picks = Vec::new();
        for core in cores {
            picks.extend(core.pick(variants)?.into_iter().map(|variant| (core, variant)));
        }
        Ok(picks)
    }
}

pub type Design<'a> = (&'a Core, &'a Variant);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::Tree;

    fn load(text: &str) -> Result<Config> {
        Config::load(&Tree::new().write("cores.toml", text))
    }

    fn names(picks: &[Design<'_>]) -> Vec<String> {
        picks.iter().map(|(c, v)| format!("{}/{}", c.name, v.name)).collect()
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
    fn empty_config_is_all_defaults() -> Result<()> {
        let cfg = load("")?;
        assert_eq!(cfg.defaults.mem_base, 0x8000_0000);
        assert_eq!(cfg.defaults.imem_latency, 1);
        assert_eq!(cfg.synth.ns_per_level, 0.045);
        assert_eq!(cfg.energy.pj_per_instret, 6.0);
        assert!(cfg.cores.is_empty());
        Ok(())
    }

    #[test]
    fn a_section_overrides_only_what_it_names() -> Result<()> {
        let cfg = load("[defaults]\nimem_latency = 3\n")?;
        assert_eq!(cfg.defaults.imem_latency, 3);
        assert_eq!(cfg.defaults.dmem_latency, 1, "the rest keep their defaults");
        Ok(())
    }

    #[test]
    fn default_variant_is_the_one_marked() -> Result<()> {
        let cfg = load(TWO)?;
        let core = cfg.core("frost").unwrap();
        assert_eq!(core.default_variant().unwrap().name, "base");
        assert_eq!(core.variant("nomuldiv").unwrap().name, "nomuldiv");
        assert!(core.variant("nosuch").is_none());
        assert!(cfg.core("nosuch").is_none());
        Ok(())
    }

    #[test]
    fn unmarked_falls_back_to_the_first_variant() -> Result<()> {
        let cfg = load(&TWO.replace("default = true", ""))?;
        assert_eq!(cfg.cores[0].default_variant().unwrap().name, "slowmd");
        Ok(())
    }

    /// A variant without the M extension cannot run an rv32im binary, so the
    /// ISA is per variant and everything else shares one build.
    #[test]
    fn isa_defaults_to_rv32im() -> Result<()> {
        let core = &load(TWO)?.cores[0];
        assert_eq!(core.variant("base").unwrap().isa, "rv32im");
        assert_eq!(core.variant("nomuldiv").unwrap().isa, "rv32i");
        Ok(())
    }

    /// Verilator wants `-GMODE=lazy`, not `-GMODE="lazy"`.
    #[test]
    fn params_print_unquoted() -> Result<()> {
        let cfg = load(TWO)?;
        let params = &cfg.cores[0].variant("nomuldiv").unwrap().params;
        assert_eq!(params["MULDIV"].to_string(), "0");
        assert_eq!(params["MODE"].to_string(), "lazy");
        Ok(())
    }

    #[test]
    fn variantless_core_refused() {
        let err = load("[[core]]\nname = \"frost\"\ndir = \"rtl/frost\"\n").unwrap_err();
        assert!(matches!(err, Error::NoVariants { .. }), "{err}");
    }

    #[test]
    fn duplicate_variant_refused() {
        let err = load(&TWO.replace("name = \"nomuldiv\"", "name = \"base\"")).unwrap_err();
        assert!(matches!(err, Error::DuplicateVariant { .. }), "{err}");
    }

    #[test]
    fn selection_defaults_to_one_variant_of_every_core() -> Result<()> {
        assert_eq!(names(&load(TWO)?.select(None, &[])?), ["frost/base"]);
        Ok(())
    }

    #[test]
    fn all_selects_every_variant_in_declaration_order() -> Result<()> {
        let cfg = load(TWO)?;
        let every = names(&cfg.select(None, &["all".into()])?);
        assert_eq!(every, ["frost/slowmd", "frost/base", "frost/nomuldiv"]);
        Ok(())
    }

    #[test]
    fn named_variants_are_selected_in_the_order_asked_for() -> Result<()> {
        let cfg = load(TWO)?;
        let picks = cfg.select(Some("frost"), &["nomuldiv".into(), "base".into()])?;
        assert_eq!(names(&picks), ["frost/nomuldiv", "frost/base"]);
        Ok(())
    }

    #[test]
    fn absent_core_refused() -> Result<()> {
        let err = load(TWO)?.select(Some("nosuch"), &[]).unwrap_err();
        assert!(matches!(err, Error::NoSuchCore(_)), "{err}");
        Ok(())
    }

    #[test]
    fn absent_variant_refused() -> Result<()> {
        let err = load(TWO)?.select(None, &["nosuch".into()]).unwrap_err();
        assert!(matches!(err, Error::NoSuchVariant { .. }), "{err}");
        Ok(())
    }

    #[test]
    fn coreless_config_refused() -> Result<()> {
        let err = load("")?.select(None, &[]).unwrap_err();
        assert!(matches!(err, Error::NoCores), "{err}");
        Ok(())
    }

    #[test]
    fn sources_are_the_sv_files_sorted() -> Result<()> {
        let tree = Tree::new();
        tree.write("rtl/frost/z_alu.sv", "");
        tree.write("rtl/frost/a_core.sv", "");
        tree.write("rtl/frost/notes.md", "");
        tree.write("rtl/frost/cold_defs.svh", "");
        let sources = load(TWO)?.cores[0].sources(tree.path())?;
        let names: Vec<String> =
            sources.iter().map(|p| p.file_name().unwrap().to_string_lossy().into()).collect();
        // .svh is included by the .sv files, not compiled alongside them
        assert_eq!(names, ["a_core.sv", "z_alu.sv"]);
        Ok(())
    }

    /// The repository's own cores.toml, which is the one every command reads.
    #[test]
    fn the_repositorys_cores_toml_is_valid() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let cfg = Config::load(&root.join("cores.toml"))?;
        assert!(!cfg.cores.is_empty());
        for core in &cfg.cores {
            assert!(core.default_variant().is_some(), "{} has a default variant", core.name);
            assert!(root.join(&core.dir).is_dir(), "{} points at a directory", core.name);
        }
        Ok(())
    }
}
