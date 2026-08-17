//! Finding the external tools, and proving they work.
//!
//! "Is clang installed" is the wrong question: this machine has a clang that
//! is happy to be asked for its version and cannot produce a RISC-V object.
//! So every probe here actually compiles, links, or elaborates something, and
//! a tool that fails the probe is not found. That is what makes `cold doctor`
//! worth running.

use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::{Error, Result, fs};

pub struct Toolchain {
    pub cc: String,
    pub ld: String,
    /// Only `cold dis` needs it; the simulator loads ELF files directly, so
    /// nothing here ever converts one to a flat image.
    pub objdump: Option<String>,
    pub verilator: String,
    pub yosys: Option<String>,
}

/// A tool named by what it has to be able to do. There is no `cc` on this
/// machine; there is a clang that can be made to produce RV32 objects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Cc,
    Ld,
    Verilator,
    Yosys,
    OpenRoad,
    Cxx,
}

impl fmt::Display for Tool {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Tool::Cc => "cc (riscv32)",
            Tool::Ld => "ld (elf32lriscv)",
            Tool::Verilator => "verilator",
            Tool::Yosys => "yosys",
            Tool::OpenRoad => "openroad",
            Tool::Cxx => "c++ (host)",
        })
    }
}

#[derive(Debug, Clone)]
pub struct Probe {
    pub tool: Tool,
    /// The command that passed the probe. `None` is the whole failure.
    pub found: Option<String>,
    pub version: String,
    /// What to do about it, when there is something to do.
    pub note: String,
    pub required: bool,
}

impl Probe {
    pub fn ok(&self) -> bool {
        self.found.is_some() || !self.required
    }
}

pub fn probe_all(tmp: &Path) -> Vec<Probe> {
    let _ = fs::create_dir(tmp);
    let cc = cc(tmp);
    let ld = ld(cc.found.as_deref(), tmp);
    let mut probes = vec![cc, ld, verilator()];
    probes.extend(silicon());
    probes.push(by_version(
        Tool::Cxx,
        "CXX",
        "c++",
        "--version",
        "verilator needs one to build the simulator",
        true,
    ));
    probes
}

/// The two tools that turn RTL into a layout, probed on their own because
/// neither `cold synth` nor `cold place` has anything to do with the compiler
/// or the simulator, and a machine that only ever synthesises should not be
/// made to have one.
pub fn silicon() -> Vec<Probe> {
    vec![
        by_version(
            Tool::Yosys,
            "COLD_YOSYS",
            "yosys",
            "--version",
            "`cold synth` and `cold place` need it",
            false,
        ),
        // OpenROAD answers `-version`, one dash, and prints its usage for
        // anything else. There is no package for it on most distributions,
        // hence the script.
        by_version(
            Tool::OpenRoad,
            "COLD_OPENROAD",
            "openroad",
            "-version",
            "only `cold place` needs it; COLD_OPENROAD=synth/openroad-docker.sh runs it in docker",
            false,
        ),
    ]
}

/// The tool found by a [`silicon`] probe, if it was.
pub fn found(probes: &[Probe], tool: Tool) -> Option<String> {
    probes.iter().find(|p| p.tool == tool).and_then(|p| p.found.clone())
}

/// Candidate names, newest first. An explicit COLD_CC/COLD_LD wins outright:
/// if you name a tool, the harness uses it and tells you when it does not work
/// rather than quietly picking another.
const CC_CANDIDATES: &[&str] = &[
    "clang-20",
    "clang-19",
    "clang-18",
    "clang-17",
    "clang",
    "riscv32-unknown-elf-gcc",
    "riscv64-unknown-elf-gcc",
    "riscv64-linux-gnu-gcc",
];
const LD_CANDIDATES: &[&str] = &[
    "ld.lld-20",
    "ld.lld-19",
    "ld.lld-18",
    "ld.lld-17",
    "ld.lld",
    "riscv32-unknown-elf-ld",
    "riscv64-unknown-elf-ld",
    "riscv64-linux-gnu-ld",
];

fn cc(tmp: &Path) -> Probe {
    let (found, note) = pick(
        "COLD_CC",
        CC_CANDIDATES,
        |cc| makes_rv32(cc, tmp),
        "cannot compile for riscv32",
        "install clang (any version with the RISC-V target) or a riscv gcc",
    );
    probe(Tool::Cc, found, note, true)
}

fn ld(cc: Option<&str>, tmp: &Path) -> Probe {
    let Some(cc) = cc else {
        return probe(Tool::Ld, None, "skipped: no working compiler to link against".into(), true);
    };
    let (found, note) = pick(
        "COLD_LD",
        LD_CANDIDATES,
        |ld| links_rv32(ld, cc, tmp),
        "cannot link elf32lriscv",
        "install lld, or a riscv binutils",
    );
    probe(Tool::Ld, found, note, true)
}

/// The named tool if it works, else the first candidate that does, else the
/// advice. Returns what was found and what to say about it.
fn pick(
    var: &str,
    candidates: &[&str],
    works: impl Fn(&str) -> bool,
    refused: &str,
    advice: &str,
) -> (Option<String>, String) {
    match env_override(var) {
        Some(named) if works(&named) => (Some(named), format!("from {var}")),
        Some(named) => (None, format!("{var}={named} {refused}")),
        None => match candidates.iter().find(|c| works(c)) {
            Some(&found) => (Some(found.to_string()), String::new()),
            None => (None, advice.to_string()),
        },
    }
}

fn probe(tool: Tool, found: Option<String>, note: String, required: bool) -> Probe {
    let version = found.as_deref().and_then(|c| version_of(c, "--version")).unwrap_or_default();
    Probe { tool, found, version, note, required }
}

/// A tool that only has to exist, identified by answering for its version.
fn by_version(
    tool: Tool,
    var: &str,
    default: &str,
    flag: &str,
    advice: &str,
    required: bool,
) -> Probe {
    let cmd = env_override(var).unwrap_or_else(|| default.into());
    let version = version_of(&cmd, flag);
    Probe {
        tool,
        note: if version.is_none() { advice.into() } else { String::new() },
        found: version.as_ref().map(|_| cmd),
        version: version.unwrap_or_default(),
        required,
    }
}

/// Verilator earns an exception: it exists on most machines at a version that
/// cannot run this harness, and "found, but 4.x" is not found.
fn verilator() -> Probe {
    let cmd = env_override("COLD_VERILATOR").unwrap_or_else(|| "verilator".into());
    let version = version_of(&cmd, "--version");
    let major = version.as_deref().map(major).unwrap_or(0);
    let note = match &version {
        Some(_) if major < 5 => {
            "verilator 5 or newer is required (this harness uses --Mdir with -G)"
        }
        Some(_) => "",
        None => "install verilator 5 or newer",
    };
    Probe {
        tool: Tool::Verilator,
        found: (major >= 5).then_some(cmd),
        version: version.unwrap_or_default(),
        note: note.to_string(),
        required: true,
    }
}

fn env_override(var: &str) -> Option<String> {
    std::env::var(var).ok().filter(|s| !s.is_empty())
}

pub fn version_of(cmd: &str, flag: &str) -> Option<String> {
    let out = Command::new(cmd).arg(flag).output().ok().filter(|o| o.status.success())?;
    // Some tools answer on stderr, and one line is all anybody reads.
    let text = String::from_utf8_lossy(&out.stdout);
    let text = if text.trim().is_empty() { String::from_utf8_lossy(&out.stderr) } else { text };
    Some(text.lines().next().unwrap_or("").trim().to_string())
}

fn major(version: &str) -> u32 {
    // "Verilator 5.050 2026-07-01 rev ..."
    version.split_whitespace().find_map(|w| w.split('.').next()?.parse().ok()).unwrap_or(0)
}

/// Does this compiler actually produce RV32 objects? Newer LLVMs bundled with
/// other language toolchains answer `--version` cheerfully and then fail on
/// the first freestanding RISC-V translation unit.
fn makes_rv32(cc: &str, tmp: &Path) -> bool {
    compile(cc, tmp, "probe.c", "int cold_probe(int x) { return x * 3; }\n").is_some()
}

fn links_rv32(ld: &str, cc: &str, tmp: &Path) -> bool {
    let Some(obj) = compile(cc, tmp, "probe_link.c", "void _start(void) {}\n") else {
        return false;
    };
    let elf = tmp.join("probe_link.elf");
    let linked = Command::new(ld)
        .args(["-m", "elf32lriscv", "-o"])
        .arg(&elf)
        .arg(&obj)
        .output()
        .is_ok_and(|o| o.status.success());
    linked && elf.exists()
}

/// Compile one freestanding translation unit for RV32, returning the object.
fn compile(cc: &str, tmp: &Path, name: &str, source: &str) -> Option<PathBuf> {
    let src = tmp.join(name);
    let obj = src.with_extension("o");
    std::fs::write(&src, source).ok()?;
    let compiled = Command::new(cc)
        .args(["--target=riscv32", "-march=rv32im", "-mabi=ilp32", "-nostdlibinc"])
        .args(["-ffreestanding", "-c"])
        .arg(&src)
        .arg("-o")
        .arg(&obj)
        .output()
        .is_ok_and(|o| o.status.success());
    (compiled && obj.exists()).then_some(obj)
}

impl Toolchain {
    /// Resolve every tool, or explain which one is missing.
    pub fn detect(tmp: &Path) -> Result<Toolchain> {
        let probes = probe_all(tmp);
        let found = |tool| probes.iter().find(|p| p.tool == tool).and_then(|p| p.found.clone());

        let (cc, ld, verilator) = (found(Tool::Cc), found(Tool::Ld), found(Tool::Verilator));
        let (Some(cc), Some(ld), Some(verilator)) = (cc, ld, verilator) else {
            return Err(Error::MissingTools(probes.into_iter().filter(|p| !p.ok()).collect()));
        };

        // llvm-objdump-18 next to clang-18, or the plain name.
        let versioned = cc.rsplit_once('-').map(|(_, v)| format!("llvm-objdump-{v}"));
        let objdump = versioned
            .filter(|c| version_of(c, "--version").is_some())
            .or_else(|| version_of("llvm-objdump", "--version").map(|_| "llvm-objdump".into()));

        Ok(Toolchain { cc, ld, objdump, verilator, yosys: found(Tool::Yosys) })
    }
}

/// Where the repository is, found by walking up from the current directory
/// until cores.toml appears. Lets `cold test` work from any subdirectory.
pub fn find_root() -> Result<PathBuf> {
    let mut dir =
        std::env::current_dir().map_err(|source| Error::Io { path: ".".into(), source })?;
    loop {
        if dir.join("cores.toml").is_file() {
            return Ok(dir);
        }
        if !dir.pop() {
            return Err(Error::NoRepository);
        }
    }
}
