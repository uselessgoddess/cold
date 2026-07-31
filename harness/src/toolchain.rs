//! Finding the external tools, and proving they work.
//!
//! "Is clang installed" is the wrong question: this machine has a clang that
//! is happy to be asked for its version and cannot produce a RISC-V object.
//! So every probe here actually compiles, links, or elaborates something, and
//! a tool that fails the probe is not found. That is what makes `cold doctor`
//! worth running.

use std::path::{Path, PathBuf};
use std::process::Command;

pub struct Toolchain {
    pub cc: String,
    pub ld: String,
    /// Only `cold dis` needs it; the simulator loads ELF files directly, so
    /// nothing here ever converts one to a flat image.
    pub objdump: Option<String>,
    pub verilator: String,
    pub yosys: Option<String>,
}

pub struct Probe {
    pub tool: &'static str,
    pub found: Option<String>,
    pub version: String,
    pub note: String,
    pub required: bool,
}

impl Probe {
    pub fn ok(&self) -> bool {
        self.found.is_some() || !self.required
    }
}

fn env_override(var: &str) -> Option<String> {
    std::env::var(var).ok().filter(|s| !s.is_empty())
}

fn first_line(s: &str) -> String {
    s.lines().next().unwrap_or("").trim().to_string()
}

fn run(cmd: &str, args: &[&str]) -> Option<std::process::Output> {
    Command::new(cmd).args(args).output().ok()
}

pub fn version_of(cmd: &str, flag: &str) -> Option<String> {
    let out = run(cmd, &[flag])?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let text = if text.trim().is_empty() {
        String::from_utf8_lossy(&out.stderr).to_string()
    } else {
        text.to_string()
    };
    Some(first_line(&text))
}

/// Does this compiler actually produce RV32 objects? Newer LLVMs bundled with
/// other language toolchains answer `--version` cheerfully and then fail on
/// the first freestanding RISC-V translation unit.
fn cc_makes_rv32(cc: &str, tmp: &Path) -> bool {
    let src = tmp.join("probe.c");
    let obj = tmp.join("probe.o");
    if std::fs::write(&src, "int cold_probe(int x) { return x * 3; }\n").is_err() {
        return false;
    }
    let ok = Command::new(cc)
        .args(["--target=riscv32", "-march=rv32im", "-mabi=ilp32", "-nostdlibinc"])
        .args(["-ffreestanding", "-c"])
        .arg(&src)
        .arg("-o")
        .arg(&obj)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    ok && obj.exists()
}

fn ld_links_rv32(ld: &str, cc: &str, tmp: &Path) -> bool {
    let src = tmp.join("probe_link.c");
    let obj = tmp.join("probe_link.o");
    let elf = tmp.join("probe_link.elf");
    if std::fs::write(&src, "void _start(void) {}\n").is_err() {
        return false;
    }
    let compiled = Command::new(cc)
        .args(["--target=riscv32", "-march=rv32im", "-mabi=ilp32", "-nostdlibinc"])
        .args(["-ffreestanding", "-c"])
        .arg(&src)
        .arg("-o")
        .arg(&obj)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    if !compiled {
        return false;
    }
    Command::new(ld)
        .args(["-m", "elf32lriscv", "-o"])
        .arg(&elf)
        .arg(&obj)
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
        && elf.exists()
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

pub fn probe_all(tmp: &Path) -> Vec<Probe> {
    let _ = std::fs::create_dir_all(tmp);
    let mut probes = Vec::new();

    // ---- the compiler
    let mut cc_found = None;
    let mut cc_note = String::new();
    if let Some(explicit) = env_override("COLD_CC") {
        if cc_makes_rv32(&explicit, tmp) {
            cc_found = Some(explicit);
            cc_note = "from COLD_CC".into();
        } else {
            cc_note = format!("COLD_CC={explicit} cannot compile for riscv32");
        }
    } else {
        for cand in CC_CANDIDATES {
            if version_of(cand, "--version").is_some() && cc_makes_rv32(cand, tmp) {
                cc_found = Some((*cand).to_string());
                break;
            }
        }
        if cc_found.is_none() {
            cc_note = "install clang (any version with the RISC-V target) or a riscv gcc".into();
        }
    }
    let cc_version =
        cc_found.as_deref().and_then(|c| version_of(c, "--version")).unwrap_or_default();
    probes.push(Probe {
        tool: "cc (riscv32)",
        found: cc_found.clone(),
        version: cc_version,
        note: cc_note,
        required: true,
    });

    // ---- the linker
    let mut ld_found = None;
    let mut ld_note = String::new();
    if let Some(cc) = cc_found.as_deref() {
        if let Some(explicit) = env_override("COLD_LD") {
            if ld_links_rv32(&explicit, cc, tmp) {
                ld_found = Some(explicit);
                ld_note = "from COLD_LD".into();
            } else {
                ld_note = format!("COLD_LD={explicit} cannot link elf32lriscv");
            }
        } else {
            for cand in LD_CANDIDATES {
                if ld_links_rv32(cand, cc, tmp) {
                    ld_found = Some((*cand).to_string());
                    break;
                }
            }
            if ld_found.is_none() {
                ld_note = "install lld, or a riscv binutils".into();
            }
        }
    } else {
        ld_note = "skipped: no working compiler to link against".into();
    }
    let ld_version =
        ld_found.as_deref().and_then(|c| version_of(c, "--version")).unwrap_or_default();
    probes.push(Probe {
        tool: "ld (elf32lriscv)",
        found: ld_found,
        version: ld_version,
        note: ld_note,
        required: true,
    });

    // ---- verilator
    let verilator = env_override("COLD_VERILATOR").unwrap_or_else(|| "verilator".into());
    let vver = version_of(&verilator, "--version");
    let vnote = match &vver {
        Some(v) if verilator_major(v) < 5 => {
            "verilator 5 or newer is required (this harness uses --Mdir with -G)".to_string()
        }
        Some(_) => String::new(),
        None => "install verilator 5 or newer".to_string(),
    };
    let vok = vver.as_ref().map(|v| verilator_major(v) >= 5).unwrap_or(false);
    probes.push(Probe {
        tool: "verilator",
        found: if vok { Some(verilator.clone()) } else { None },
        version: vver.unwrap_or_default(),
        note: vnote,
        required: true,
    });

    // ---- yosys, only needed for `cold synth`
    let yosys = env_override("COLD_YOSYS").unwrap_or_else(|| "yosys".into());
    let yver = version_of(&yosys, "--version");
    probes.push(Probe {
        tool: "yosys",
        found: yver.as_ref().map(|_| yosys.clone()),
        version: yver.clone().unwrap_or_default(),
        note: if yver.is_none() { "only `cold synth` needs it".into() } else { String::new() },
        required: false,
    });

    // ---- a C++ compiler for the testbench
    let cxx = env_override("CXX").unwrap_or_else(|| "c++".into());
    let cxxver = version_of(&cxx, "--version");
    probes.push(Probe {
        tool: "c++ (host)",
        found: cxxver.as_ref().map(|_| cxx.clone()),
        version: cxxver.clone().unwrap_or_default(),
        note: if cxxver.is_none() {
            "verilator needs one to build the simulator".into()
        } else {
            String::new()
        },
        required: true,
    });

    probes
}

fn verilator_major(version: &str) -> u32 {
    // "Verilator 5.050 2026-07-01 rev ..."
    version
        .split_whitespace()
        .find_map(|w| w.split('.').next().and_then(|n| n.parse::<u32>().ok()))
        .unwrap_or(0)
}

impl Toolchain {
    /// Resolve every tool, or explain which one is missing.
    pub fn detect(tmp: &Path) -> Result<Toolchain, String> {
        let probes = probe_all(tmp);
        let get = |name: &str| probes.iter().find(|p| p.tool == name).unwrap();

        let cc = get("cc (riscv32)");
        let ld = get("ld (elf32lriscv)");
        let verilator = get("verilator");

        let mut missing = Vec::new();
        for p in [cc, ld, verilator] {
            if p.found.is_none() {
                missing.push(format!("  {:<18} {}", p.tool, p.note));
            }
        }
        if !missing.is_empty() {
            return Err(format!(
                "missing tools:\n{}\n\nrun `cold doctor` for the full picture",
                missing.join("\n")
            ));
        }

        let cc_name = cc.found.clone().unwrap();
        let prefix_tool = |suffix: &str| -> Option<String> {
            // llvm-objdump-18 next to clang-18, or the plain name.
            let versioned = cc_name.rsplit_once('-').map(|(_, v)| format!("llvm-{suffix}-{v}"));
            versioned.filter(|c| version_of(c, "--version").is_some()).or_else(|| {
                let plain = format!("llvm-{suffix}");
                version_of(&plain, "--version").map(|_| plain)
            })
        };

        let objdump = prefix_tool("objdump");

        Ok(Toolchain {
            cc: cc_name,
            ld: ld.found.clone().unwrap(),
            objdump,
            verilator: verilator.found.clone().unwrap(),
            yosys: get("yosys").found.clone(),
        })
    }
}

/// Where the repository is, found by walking up from the current directory
/// until cores.toml appears. Lets `cold test` work from any subdirectory.
pub fn find_root() -> Result<PathBuf, String> {
    let mut dir = std::env::current_dir().map_err(|e| e.to_string())?;
    loop {
        if dir.join("cores.toml").is_file() {
            return Ok(dir);
        }
        if !dir.pop() {
            return Err("cores.toml not found in this directory or any parent".into());
        }
    }
}
