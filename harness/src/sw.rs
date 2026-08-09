//! Building the bare-metal programs.
//!
//! Everything in sw/ is compiled per ISA, not per variant: a MULDIV=0 core and
//! a MULDIV=1 core differ in what the hardware provides, and the rv32i build
//! calls the soft multiply in libcold.c instead. Two variants with the same ISA
//! share the same ELF files, which is the point -- comparing two designs on two
//! different binaries would not be comparing the designs.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::{Result, Toolchain};

#[derive(Debug, Clone)]
pub struct Needs {
    /// "M" extension.
    pub muldiv: bool,
}

impl Needs {
    pub fn none() -> Self {
        Self { muldiv: false }
    }
}

#[derive(Debug, Clone)]
pub struct Program {
    pub name: String,
    pub suite: String,
    /// Every source that goes into this program, already sorted.
    pub sources: Vec<PathBuf>,
    /// Extra include directories, for a multi-file benchmark that has its own.
    pub includes: Vec<PathBuf>,
    pub needs: Needs,
    /// A foreign suite that brings its own linker script and its own startup
    /// code. `None` means sw/common/link.ld plus crt0 and libcold, which is
    /// every program we write ourselves.
    pub link_script: Option<PathBuf>,
    /// Compiler flags this program needs and the others must not have. Code we
    /// wrote never sets these; code from 1984 does.
    pub cflags: Vec<String>,
}

/// riscv-tests is not ours and is not in the repository; sw/fetch-riscv-tests.sh
/// puts it here. The name is also the suite name, so its ELFs and reports land
/// in their own directory rather than mixed in with sw/tests.
pub const RISCV_TESTS: &str = "riscv-tests";

pub fn riscv_tests_dir(root: &Path) -> PathBuf {
    root.join("third_party").join(RISCV_TESTS)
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
                needs: Needs { muldiv: sources.iter().any(|s| uses_muldiv(s)) },
                name,
                suite: suite.to_string(),
                includes: vec![path.clone()],
                sources,
                link_script: None,
                cflags: Vec::new(),
            });
        } else if is_source(&path) {
            let name = path.file_stem().unwrap().to_string_lossy().into_owned();
            out.push(Program {
                needs: Needs { muldiv: uses_muldiv(&path) },
                name,
                suite: suite.to_string(),
                sources: vec![path],
                includes: vec![],
                link_script: None,
                cflags: Vec::new(),
            });
        }
    }
    Ok(out)
}

/// The official RISC-V instruction tests, if someone fetched them.
///
/// Every test is one assembly file that ends by writing a verdict to `tohost`,
/// which the testbench already understands, so there is nothing to translate:
/// the suite is compiled with its own macros and its own linker script and run
/// like anything else. An absent third_party/riscv-tests is not an error --
/// the harness has to work in a fresh clone -- so this returns no programs and
/// `cold test` says where they went.
pub fn riscv_tests(root: &Path) -> std::io::Result<Vec<Program>> {
    let base = riscv_tests_dir(root);
    let env = base.join("env");
    let script = env.join("p/link.ld");
    let mut out = Vec::new();
    if !script.is_file() {
        return Ok(out);
    }
    // p/ is the "physical memory, machine mode" environment: no virtual memory,
    // no supervisor, which is exactly what cold implements. Its riscv_test.h
    // decides what RVTEST_RV32U expands to, and the macros directory holds the
    // TEST_* checks the bodies are written in.
    let includes = vec![base.join("isa/macros/scalar"), env.join("p"), env];

    for set in ["rv32ui", "rv32um"] {
        let dir = base.join("isa").join(set);
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        let mut sources: Vec<PathBuf> =
            entries.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| is_source(p)).collect();
        sources.sort();
        for src in sources {
            let stem = src.file_stem().unwrap().to_string_lossy().into_owned();
            out.push(Program {
                name: format!("{set}-p-{stem}"),
                suite: RISCV_TESTS.to_string(),
                // Everything under rv32um is the M extension by definition, and
                // the sw/ heuristic would miss it: these files write `mul`
                // through a macro, never as the first word of a line.
                needs: Needs { muldiv: set == "rv32um" },
                sources: vec![src],
                includes: includes.clone(),
                link_script: Some(script.clone()),
                cflags: Vec::new(),
            });
        }
    }
    Ok(out)
}

/// The name of the port directory, of the third_party directory and of the
/// program, all deliberately the same.
pub const COREMARK: &str = "coremark";

/// CoreMark, if someone fetched it.
///
/// EEMBC's sources are used untouched; everything platform-specific is in
/// sw/coremark, which is what the run rules require and what makes the cycle
/// count comparable to anyone else's. Returns one program or none.
pub fn coremark(root: &Path) -> std::io::Result<Vec<Program>> {
    let base = root.join("third_party").join(COREMARK);
    let port = root.join("sw").join(COREMARK);
    let mut sources = vec![port.join("core_portme.c")];
    // The five files of the benchmark proper. Named rather than globbed: the
    // repository also holds a dozen ports of its own, and picking them up
    // would give the program two definitions of every one of these functions.
    for f in ["core_main.c", "core_list_join.c", "core_matrix.c", "core_state.c", "core_util.c"] {
        let p = base.join(f);
        if !p.is_file() {
            return Ok(Vec::new());
        }
        sources.push(p);
    }
    Ok(vec![Program {
        name: COREMARK.to_string(),
        // It is a benchmark, so it belongs to the suite `cold bench` and
        // `cold compare` run; it validates its own CRCs on the way through,
        // which is more than most benchmarks do.
        suite: "bench".to_string(),
        needs: Needs::none(),
        sources,
        includes: vec![port, base],
        link_script: None,
        cflags: Vec::new(),
    }])
}

/// The other name that turns up in every core's datasheet.
pub const DHRYSTONE: &str = "dhrystone";

/// Dhrystone, if riscv-tests is here -- their copy of it is where these
/// sources come from, so `sw/fetch-riscv-tests.sh` fetches this too.
///
/// The port is sw/dhrystone, and it is mostly headers: the benchmark asks for
/// stdio.h, string.h and alloca.h, which on a machine with no libc have to
/// come from somewhere. Putting the port directory first on the include path
/// also shadows riscv-tests' benchmarks/common/util.h, whose setStats talks to
/// a host we do not have.
pub fn dhrystone(root: &Path) -> std::io::Result<Vec<Program>> {
    let base = riscv_tests_dir(root).join("benchmarks").join(DHRYSTONE);
    let port = root.join("sw").join(DHRYSTONE);
    let mut sources = vec![port.join("dhry_portme.c")];
    for f in ["dhrystone_main.c", "dhrystone.c"] {
        let p = base.join(f);
        if !p.is_file() {
            return Ok(Vec::new());
        }
        sources.push(p);
    }
    Ok(vec![Program {
        name: DHRYSTONE.to_string(),
        suite: "bench".to_string(),
        // Dhrystone divides -- `Int_1_Loc = Int_2_Loc / Int_3_Loc` is in the
        // timed loop -- but it runs on a core without the M extension too,
        // through libcold's software divide, which is the comparison worth
        // being able to make.
        needs: Needs::none(),
        sources,
        includes: vec![port, base],
        link_script: None,
        // Dhrystone is written in the C of 1984: functions without prototypes,
        // parameters declared between the parenthesis and the brace, and an
        // omitted return type meaning int. A compiler from 2024 rejects all
        // three by default. Nothing here may modernise the sources -- a
        // rewritten Dhrystone is not Dhrystone -- so the compiler is asked to
        // accept them, for this program only.
        cflags: [
            "-Wno-implicit-int",
            "-Wno-implicit-function-declaration",
            "-Wno-deprecated-non-prototype",
            "-Wno-unknown-pragmas",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect(),
    }])
}

/// The port directory, the third_party directory, and the prefix every one of
/// these programs is reported under.
pub const EMBENCH: &str = "embench";

/// The one benchmark that needs arithmetic this repository does not link.
///
/// wikisort computes `sqrt` of a double. A core with no FPU reaches that
/// through compiler-rt or libgcc -- __floatsidf, __fixdfsi and a soft-float
/// square root -- and cold links neither: every instruction a program executes
/// comes from sw/, which is what makes "the same binary on two cores" true and
/// a cycle count attributable to the design. Linking someone else's soft-float
/// library would put thousands of instructions nobody here wrote inside the
/// region of interest, and this benchmark would then mostly measure them.
///
/// The other benchmarks with floating point in them -- depthconv and xgboost --
/// are not here, because they link: their float arithmetic is either single
/// precision the compiler expands inline or code the optimiser drops. They are
/// built and run like the rest, and they verify their own results like the rest.
const EMBENCH_NEEDS_FLOAT: &[&str] = &["wikisort"];

/// Embench IoT, if someone fetched it: one program per directory under src/.
///
/// Each benchmark is its own program with its own verification -- Embench's
/// main() returns non-zero when verify_benchmark fails, which is exactly the
/// verdict `cold bench` already reads -- so twenty of them arrive as twenty
/// rows in the table rather than one number.
pub fn embench(root: &Path) -> std::io::Result<Vec<Program>> {
    let base = root.join("third_party").join(EMBENCH);
    let support = base.join("support");
    let port = root.join("sw").join(EMBENCH);
    let src = base.join("src");
    if !support.join("main.c").is_file() || !src.is_dir() {
        return Ok(Vec::new());
    }

    // main.c is the same for every benchmark, beebsc.c is the library they
    // share, and board.c/chip.c are wrappers around a board support file that
    // the Python build system copies into place. Ours is already in the port
    // directory, so those two wrappers are not used.
    let common =
        vec![port.join("boardsupport.c"), support.join("main.c"), support.join("beebsc.c")];

    let mut dirs: Vec<PathBuf> =
        std::fs::read_dir(&src)?.filter_map(|e| e.ok()).map(|e| e.path()).collect();
    dirs.sort();

    let mut out = Vec::new();
    for dir in dirs {
        let name = dir.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if !dir.is_dir() || EMBENCH_NEEDS_FLOAT.contains(&name.as_str()) {
            continue;
        }
        let mut sources = common.clone();
        let mut own: Vec<PathBuf> = std::fs::read_dir(&dir)?
            .filter_map(|e| e.ok())
            .map(|e| e.path())
            .filter(|p| is_source(p))
            .collect();
        if own.is_empty() {
            continue;
        }
        own.sort();
        sources.extend(own);
        out.push(Program {
            name: format!("{EMBENCH}-{name}"),
            suite: "bench".to_string(),
            needs: Needs::none(),
            sources,
            // The port first, so its stdio.h is the one found; then support/,
            // then the benchmark's own directory.
            includes: vec![port.clone(), support.clone(), dir],
            link_script: None,
            cflags: [
                // Embench scales each benchmark by these two. The global one is
                // 1 in Embench's own default configuration and is left there;
                // the warm-up is not, because a core with no caches warms
                // nothing and every repetition would be pure simulation time.
                "-DGLOBAL_SCALE_FACTOR=1",
                "-DWARMUP_HEAT=0",
                // GNU C of the 2010s: old-style definitions and a few unused
                // results. The sources are used as published, so the warnings
                // are turned off rather than the code changed.
                "-Wno-implicit-function-declaration",
                "-Wno-deprecated-non-prototype",
                "-Wno-unknown-pragmas",
            ]
            .iter()
            .map(|s| s.to_string())
            .collect(),
        });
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

    /// `inputs` are the files the stamp cannot see: a foreign suite lives
    /// outside sw/, so re-fetching riscv-tests would otherwise leave every
    /// object it produced looking up to date.
    fn fresh(&self, target: &Path, inputs: &[&Path]) -> bool {
        let Ok(t) = target.metadata().and_then(|m| m.modified()) else { return false };
        for i in inputs {
            match i.metadata().and_then(|m| m.modified()) {
                Ok(m) if m > t => return false,
                _ => {}
            }
        }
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

    fn compile(
        &self,
        src: &Path,
        obj: &Path,
        extra_inc: &[PathBuf],
        extra_flags: &[String],
    ) -> Result<()> {
        if self.fresh(obj, &[src]) {
            return Ok(());
        }
        if let Some(parent) = obj.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut cmd = Command::new(&self.tc.cc);
        cmd.args(self.cflags());
        for inc in extra_inc {
            cmd.arg(format!("-I{}", inc.display()));
        }
        cmd.args(extra_flags);
        cmd.arg("-c").arg(src).arg("-o").arg(obj);
        run(cmd, self.verbose)
    }

    fn link(&self, objs: &[PathBuf], elf: &Path, script: &Path) -> Result<()> {
        let mut inputs: Vec<&Path> = objs.iter().map(|p| p.as_path()).collect();
        inputs.push(script);
        if self.fresh(elf, &inputs) {
            return Ok(());
        }
        let mut cmd = Command::new(&self.tc.ld);
        cmd.args(["-m", "elf32lriscv", "--no-relax", "-T"])
            .arg(script)
            .arg("-o")
            .arg(elf)
            .args(objs);
        run(cmd, self.verbose)
    }

    /// crt0 and the runtime, shared by every program with this ISA.
    fn runtime(&self) -> Result<Vec<PathBuf>> {
        let common = self.root.join("sw/common");
        let out = self.out_dir();
        let mut objs = Vec::new();
        for (src, obj) in [("crt0.S", "crt0.o"), ("libcold.c", "libcold.o")] {
            let o = out.join(obj);
            self.compile(&common.join(src), &o, &[], &[])?;
            objs.push(o);
        }
        Ok(objs)
    }

    pub fn build(&self, prog: &Program) -> Result<PathBuf> {
        let out = self.out_dir().join(&prog.suite);
        // A program that brings its own linker script brings its own reset
        // vector too; linking our crt0 next to it would give the image two.
        let mut objs = match &prog.link_script {
            Some(_) => Vec::new(),
            None => self.runtime()?,
        };
        let mut includes = prog.includes.clone();
        includes.push(self.root.join("sw").join(&prog.suite));

        for src in &prog.sources {
            let stem = src.file_name().unwrap().to_string_lossy();
            let obj = out.join(&prog.name).join(format!("{stem}.o"));
            self.compile(src, &obj, &includes, &prog.cflags)?;
            objs.push(obj);
        }

        let elf = out.join(format!("{}.elf", prog.name));
        std::fs::create_dir_all(elf.parent().unwrap())?;
        let script =
            prog.link_script.clone().unwrap_or_else(|| self.root.join("sw/common/link.ld"));
        self.link(&objs, &elf, &script)?;
        Ok(elf)
    }
}

fn run(mut cmd: Command, verbose: bool) -> Result<()> {
    if verbose {
        eprintln!("+ {}", pretty(&cmd));
    }
    let out = cmd
        .output()
        .map_err(|e| anyhow::anyhow!("{}: {e}", cmd.get_program().to_string_lossy()))?;
    if !out.status.success() {
        return Err(anyhow::anyhow!(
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

// ---------------------------------------------------------------------------
// Tests
//
// Discovery is where a suite silently loses a program: a directory with no
// sources, a header mistaken for one, a benchmark whose sources are fetched
// into a path that moved. The tests build small trees and check what came back,
// including the cases where the answer is deliberately nothing -- a fresh clone
// has none of the third-party suites, and the harness has to work there.
// ---------------------------------------------------------------------------
#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::TempDir;

    fn names(progs: &[Program]) -> Vec<String> {
        progs.iter().map(|p| p.name.clone()).collect()
    }

    #[test]
    fn a_suite_is_files_and_directories_of_files() {
        let t = TempDir::new("discover");
        t.write("sw/tests/alu.c", "int main(void) { return 0; }\n");
        t.write("sw/tests/traps.S", "  li a0, 0\n");
        t.write("sw/tests/README.md", "not a program\n");
        t.write("sw/tests/pipeline/main.c", "int main(void) { return 0; }\n");
        t.write("sw/tests/pipeline/helper.c", "void h(void) {}\n");
        t.write("sw/tests/pipeline/helper.h", "void h(void);\n");
        t.dir("sw/tests/notyet");

        let progs = discover(t.path(), "tests").expect("discovers");
        // sorted by path, and the empty directory and the readme are not programs
        assert_eq!(names(&progs), ["alu", "pipeline", "traps"]);

        let dir_prog = &progs[1];
        assert_eq!(dir_prog.sources.len(), 2, "the header is not compiled");
        assert_eq!(dir_prog.includes, vec![t.path().join("sw/tests/pipeline")]);
        assert!(progs.iter().all(|p| p.suite == "tests" && p.link_script.is_none()));
    }

    #[test]
    fn a_suite_that_is_not_there_is_not_an_error() {
        let t = TempDir::new("discover-empty");
        assert!(discover(t.path(), "tests").expect("no suite is fine").is_empty());
    }

    /// An assembly program that writes `mul` is testing the hardware
    /// multiplier; there is no software substitute that keeps it meaningful, so
    /// it has to be excluded from a core built without M. C is different: the
    /// compiler calls libcold's __mulsi3 and the program still means something.
    #[test]
    fn assembly_that_uses_the_multiplier_says_so() {
        let t = TempDir::new("muldiv");
        t.write("sw/tests/mult.S", "  li a1, 3\n  mul a0, a1, a2\n  ret\n");
        t.write("sw/tests/adds.S", "  add a0, a1, a2\n  ret\n");
        // a mnemonic is a whole word: `mulberry` is a label, not a multiply
        t.write("sw/tests/label.S", "mulberry:\n  ret\n");
        t.write("sw/tests/calc.c", "int f(int a, int b) { return a * b / 3; }\n");

        let progs = discover(t.path(), "tests").expect("discovers");
        let by = |n: &str| progs.iter().find(|p| p.name == n).expect("program").needs.muldiv;
        assert!(by("mult"));
        assert!(!by("adds"));
        assert!(!by("label"));
        assert!(!by("calc"), "C reaches the soft multiply instead");
    }

    // ---- the suites that come from elsewhere -------------------------------

    #[test]
    fn the_fetched_suites_are_absent_in_a_fresh_clone() {
        let t = TempDir::new("fresh");
        assert!(riscv_tests(t.path()).expect("ok").is_empty());
        assert!(coremark(t.path()).expect("ok").is_empty());
        assert!(dhrystone(t.path()).expect("ok").is_empty());
        assert!(embench(t.path()).expect("ok").is_empty());
    }

    #[test]
    fn riscv_tests_are_named_after_their_set() {
        let t = TempDir::new("riscv-tests");
        t.write("third_party/riscv-tests/env/p/link.ld", "SECTIONS { }\n");
        t.write("third_party/riscv-tests/isa/rv32ui/add.S", "");
        t.write("third_party/riscv-tests/isa/rv32ui/sub.S", "");
        t.write("third_party/riscv-tests/isa/rv32ui/Makefrag", "not a test\n");
        t.write("third_party/riscv-tests/isa/rv32um/mul.S", "");

        let progs = riscv_tests(t.path()).expect("discovers");
        assert_eq!(names(&progs), ["rv32ui-p-add", "rv32ui-p-sub", "rv32um-p-mul"]);
        assert!(progs.iter().all(|p| p.suite == RISCV_TESTS && p.link_script.is_some()));
        // rv32um is the M extension by definition, and its sources reach the
        // instruction through a macro the sw/ heuristic would never see
        assert_eq!(progs.iter().filter(|p| p.needs.muldiv).count(), 1);
        assert!(progs[2].needs.muldiv);
    }

    #[test]
    fn coremark_needs_all_five_of_its_sources() {
        let t = TempDir::new("coremark");
        t.write("sw/coremark/core_portme.c", "");
        for f in ["core_main.c", "core_list_join.c", "core_matrix.c", "core_state.c"] {
            t.write(&format!("third_party/coremark/{f}"), "");
        }
        // four of five: a half-fetched tree is no benchmark rather than a
        // benchmark that fails to link
        assert!(coremark(t.path()).expect("ok").is_empty());

        t.write("third_party/coremark/core_util.c", "");
        let progs = coremark(t.path()).expect("ok");
        assert_eq!(names(&progs), [COREMARK]);
        assert_eq!(progs[0].suite, "bench");
        assert_eq!(progs[0].sources.len(), 6, "the port plus the five");
        // the port comes first on the include path, so its headers win
        assert_eq!(progs[0].includes[0], t.path().join("sw/coremark"));
    }

    #[test]
    fn dhrystone_comes_from_the_riscv_tests_checkout() {
        let t = TempDir::new("dhrystone");
        t.write("sw/dhrystone/dhry_portme.c", "");
        t.write("third_party/riscv-tests/benchmarks/dhrystone/dhrystone_main.c", "");
        t.write("third_party/riscv-tests/benchmarks/dhrystone/dhrystone.c", "");

        let progs = dhrystone(t.path()).expect("ok");
        assert_eq!(names(&progs), [DHRYSTONE]);
        // the C of 1984 needs the compiler told, and only for this program
        assert!(progs[0].cflags.contains(&"-Wno-implicit-int".to_string()));
        assert_eq!(progs[0].includes[0], t.path().join("sw/dhrystone"));
    }

    fn embench_tree() -> TempDir {
        let t = TempDir::new("embench");
        t.write("sw/embench/boardsupport.c", "");
        t.write("sw/embench/stdio.h", "");
        t.write("third_party/embench/support/main.c", "");
        t.write("third_party/embench/support/beebsc.c", "");
        t.write("third_party/embench/src/crc32/crc_32.c", "");
        t.write("third_party/embench/src/nettle-aes/nettle-aes.c", "");
        t.write("third_party/embench/src/nettle-aes/nettle-aes.h", "");
        t
    }

    #[test]
    fn embench_is_one_program_per_directory() {
        let t = embench_tree();
        let progs = embench(t.path()).expect("discovers");
        assert_eq!(names(&progs), ["embench-crc32", "embench-nettle-aes"]);

        let p = &progs[0];
        assert_eq!(p.suite, "bench", "they are benchmarks, not their own suite");
        // the shared three, then the benchmark's own source
        assert_eq!(p.sources.len(), 4);
        assert!(p.sources[0].ends_with("sw/embench/boardsupport.c"));
        assert!(p.sources.last().unwrap().ends_with("crc_32.c"));
        // the port first, so its stdio.h is the one found
        assert_eq!(p.includes[0], t.path().join("sw/embench"));
        assert!(p.cflags.iter().any(|f| f == "-DGLOBAL_SCALE_FACTOR=1"));
        assert!(p.cflags.iter().any(|f| f == "-DWARMUP_HEAT=0"));
    }

    /// wikisort takes the square root of a double, which needs compiler-rt or
    /// libgcc, and this repository links neither on purpose.
    #[test]
    fn embench_leaves_out_the_benchmark_that_cannot_link() {
        let t = embench_tree();
        t.write("third_party/embench/src/wikisort/wikisort.c", "");
        let progs = embench(t.path()).expect("discovers");
        assert!(!names(&progs).contains(&"embench-wikisort".to_string()));
        assert_eq!(progs.len(), 2);
    }

    /// A benchmark whose sources are not there at all is not an empty program.
    #[test]
    fn embench_skips_a_directory_with_no_sources() {
        let t = embench_tree();
        t.dir("third_party/embench/src/empty");
        t.write("third_party/embench/src/README.md", "");
        assert_eq!(embench(t.path()).expect("discovers").len(), 2);
    }
}
