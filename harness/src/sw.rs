//! Building the bare-metal programs.
//!
//! Everything in sw/ is compiled per ISA, not per variant: a MULDIV=0 core and
//! a MULDIV=1 core differ in what the hardware provides, and the rv32i build
//! calls the soft multiply in libcold.c instead. Two variants with the same ISA
//! share the same ELF files, which is the point -- comparing two designs on two
//! different binaries would not be comparing the designs.

use crate::toolchain::Toolchain;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone)]
pub struct Program {
    pub name: String,
    pub suite: String,
    /// Every source that goes into this program, already sorted.
    pub sources: Vec<PathBuf>,
    /// Extra include directories, for a multi-file benchmark that has its own.
    pub includes: Vec<PathBuf>,
    /// Programs that use `mul` explicitly cannot run on a core without M.
    pub needs_muldiv: bool,
}

/// Find the programs in one suite directory. A program is either a single
/// source file, or a directory of sources named after the program.
pub fn discover(root: &Path, suite: &str) -> std::io::Result<Vec<Program>> {
    let dir = root.join("sw").join(suite);
    let mut out = Vec::new();
    if !dir.is_dir() {
        return Ok(out);
    }
    let mut entries: Vec<_> = std::fs::read_dir(&dir)?.filter_map(|e| e.ok()).collect();
    entries.sort_by_key(|e| e.path());

    for e in entries {
        let path = e.path();
        if path.is_dir() {
            let mut sources: Vec<PathBuf> = std::fs::read_dir(&path)?
                .filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| is_source(p))
                .collect();
            sources.sort();
            if sources.is_empty() {
                continue;
            }
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            out.push(Program {
                needs_muldiv: sources.iter().any(|s| uses_muldiv(s)),
                name,
                suite: suite.to_string(),
                includes: vec![path.clone()],
                sources,
            });
        } else if is_source(&path) {
            let name = path.file_stem().unwrap().to_string_lossy().into_owned();
            out.push(Program {
                needs_muldiv: uses_muldiv(&path),
                name,
                suite: suite.to_string(),
                sources: vec![path],
                includes: vec![],
            });
        }
    }
    Ok(out)
}

fn is_source(p: &Path) -> bool {
    matches!(p.extension().and_then(|e| e.to_str()), Some("c") | Some("S"))
}

/// An assembly program that writes `mul` or `div` is testing the hardware
/// multiplier, and there is no soft-float trick that makes it meaningful on a
/// core without one. C programs are fine either way: the compiler emits a call
/// to __mulsi3 when the target has no M.
fn uses_muldiv(p: &Path) -> bool {
    if p.extension().and_then(|e| e.to_str()) != Some("S") {
        return false;
    }
    let Ok(text) = std::fs::read_to_string(p) else { return false };
    text.lines().any(|l| {
        let l = l.trim();
        ["mul", "mulh", "mulhu", "mulhsu", "div", "divu", "rem", "remu"]
            .iter()
            .any(|m| l.starts_with(m) && l[m.len()..].starts_with(char::is_whitespace))
    })
}

pub struct SwBuilder<'a> {
    pub tc: &'a Toolchain,
    pub root: PathBuf,
    pub isa: String,
    pub opt: String,
    pub verbose: bool,
    /// Newest modification time anywhere under sw/. Coarse on purpose: a
    /// header in sw/common is reachable from every translation unit, and
    /// tracking that properly means a dependency file format nobody will read.
    /// sw/ rebuilds in under a second, so "anything changed" is good enough.
    pub stamp: Option<std::time::SystemTime>,
}

impl<'a> SwBuilder<'a> {
    pub fn new(tc: &'a Toolchain, root: &Path, isa: &str, opt: &str, verbose: bool) -> Self {
        SwBuilder {
            tc,
            root: root.to_path_buf(),
            isa: isa.to_string(),
            opt: opt.to_string(),
            verbose,
            stamp: newest(&root.join("sw")),
        }
    }

    fn fresh(&self, target: &Path) -> bool {
        let Ok(t) = target.metadata().and_then(|m| m.modified()) else { return false };
        match self.stamp {
            Some(s) => s <= t,
            None => true,
        }
    }

    pub fn out_dir(&self) -> PathBuf {
        self.root.join("build/sw").join(&self.isa)
    }

    fn cflags(&self) -> Vec<String> {
        let common = self.root.join("sw/common");
        let mut v: Vec<String> = vec![
            "--target=riscv32".into(),
            format!("-march={}", self.isa),
            "-mabi=ilp32".into(),
            "-mno-relax".into(),
            "-nostdlibinc".into(),
            "-ffreestanding".into(),
            "-fno-builtin".into(),
            "-fno-stack-protector".into(),
            "-fno-common".into(),
            format!("-{}", self.opt),
            "-g".into(),
            "-Wall".into(),
            format!("-I{}", common.display()),
        ];
        // The compiler must not invent a call to a libc we do not have.
        v.push("-mcmodel=medany".into());
        v
    }

    fn compile(&self, src: &Path, obj: &Path, extra_inc: &[PathBuf]) -> Result<(), String> {
        if self.fresh(obj) {
            return Ok(());
        }
        if let Some(parent) = obj.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut cmd = Command::new(&self.tc.cc);
        cmd.args(self.cflags());
        for inc in extra_inc {
            cmd.arg(format!("-I{}", inc.display()));
        }
        cmd.arg("-c").arg(src).arg("-o").arg(obj);
        run(cmd, self.verbose)
    }

    fn link(&self, objs: &[PathBuf], elf: &Path) -> Result<(), String> {
        if self.fresh(elf) {
            return Ok(());
        }
        let script = self.root.join("sw/common/link.ld");
        let mut cmd = Command::new(&self.tc.ld);
        cmd.args(["-m", "elf32lriscv", "--no-relax", "-T"])
            .arg(&script)
            .arg("-o")
            .arg(elf)
            .args(objs);
        run(cmd, self.verbose)
    }

    /// crt0 and the runtime, shared by every program with this ISA.
    fn runtime(&self) -> Result<Vec<PathBuf>, String> {
        let common = self.root.join("sw/common");
        let out = self.out_dir();
        let mut objs = Vec::new();
        for (src, obj) in [("crt0.S", "crt0.o"), ("libcold.c", "libcold.o")] {
            let o = out.join(obj);
            self.compile(&common.join(src), &o, &[])?;
            objs.push(o);
        }
        Ok(objs)
    }

    pub fn build(&self, prog: &Program) -> Result<PathBuf, String> {
        let out = self.out_dir().join(&prog.suite);
        let mut objs = self.runtime()?;
        let mut includes = prog.includes.clone();
        includes.push(self.root.join("sw").join(&prog.suite));

        for src in &prog.sources {
            let stem = src.file_name().unwrap().to_string_lossy();
            let obj = out.join(&prog.name).join(format!("{stem}.o"));
            self.compile(src, &obj, &includes)?;
            objs.push(obj);
        }

        let elf = out.join(format!("{}.elf", prog.name));
        std::fs::create_dir_all(elf.parent().unwrap()).map_err(|e| e.to_string())?;
        self.link(&objs, &elf)?;
        Ok(elf)
    }
}

fn run(mut cmd: Command, verbose: bool) -> Result<(), String> {
    if verbose {
        eprintln!("+ {}", pretty(&cmd));
    }
    let out = cmd.output().map_err(|e| format!("{}: {e}", cmd.get_program().to_string_lossy()))?;
    if !out.status.success() {
        return Err(format!(
            "{}\n{}{}",
            pretty(&cmd),
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    Ok(())
}

pub fn pretty(cmd: &Command) -> String {
    let mut s = cmd.get_program().to_string_lossy().into_owned();
    for a in cmd.get_args() {
        s.push(' ');
        s.push_str(&a.to_string_lossy());
    }
    s
}

/// The newest modification time anywhere under a directory tree. Used to
/// invalidate everything when a shared header or the linker script changes.
pub fn newest(dir: &Path) -> Option<std::time::SystemTime> {
    let mut newest = None;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else { continue };
        for e in entries.filter_map(|e| e.ok()) {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if let Ok(t) = p.metadata().and_then(|m| m.modified()) {
                if newest.map(|n| t > n).unwrap_or(true) {
                    newest = Some(t);
                }
            }
        }
    }
    newest
}
