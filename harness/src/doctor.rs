//! `cold doctor`: everything that has to be true before a number is worth
//! believing, checked in one place.
//!
//! The tool probes are in toolchain.rs because they actually compile things.
//! What lives here is the consistency checking: the event table is written
//! twice, once in SystemVerilog and once in C++, and if the two ever drift the
//! harness would keep running and quietly attribute cycles to the wrong event.
//! That is precisely the failure a harness must not have.
//!
//! Nothing here prints: [`examine`] returns what it found and `cold doctor`
//! lays it out, which is also what lets the tests read the answers.

use std::collections::BTreeSet;
use std::fmt;
use std::path::Path;

use crate::config::Config;
use crate::toolchain::Probe;
use crate::{Error, Result, fs, place, sw, synth, toolchain};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Ok,
    Absent,
    Broken,
}

impl fmt::Display for State {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            State::Ok => "ok",
            State::Absent => "absent",
            State::Broken => "BROKEN",
        })
    }
}

pub struct Check {
    pub name: String,
    pub state: State,
    pub found: String,
    pub detail: String,
}

impl Check {
    pub fn ok(&self) -> bool {
        self.state != State::Broken
    }
}

pub struct Doctor {
    pub tools: Vec<Check>,
    pub repository: Vec<Check>,
}

impl Doctor {
    pub fn healthy(&self) -> bool {
        self.tools.iter().chain(&self.repository).all(Check::ok)
    }
}

pub fn examine(root: &Path, cfg: &Config) -> Doctor {
    let mut tools: Vec<_> =
        toolchain::probe_all(&root.join("build/doctor")).iter().map(tool).collect();
    tools.extend(fetched(root));

    let mut repository = vec![events_agree(root)];
    repository.extend(cores_declare_contract(root, cfg));

    Doctor { tools, repository }
}

fn tool(probe: &Probe) -> Check {
    let state = match (probe.found.is_some(), probe.required) {
        (true, _) => State::Ok,
        (false, true) => State::Broken,
        (false, false) => State::Absent,
    };
    let detail = [probe.version.as_str(), probe.note.as_str()];
    Check {
        name: probe.tool.to_string(),
        state,
        found: probe.found.clone().unwrap_or_else(|| "-".into()),
        detail: detail.iter().filter(|d| !d.is_empty()).copied().collect::<Vec<_>>().join("; "),
    }
}

/// The pieces someone has to fetch. None of them is a failure -- the harness
/// has to work in a fresh clone -- and every one of them changes what a run
/// covers, so the doctor says which way it went instead of staying quiet.
fn fetched(root: &Path) -> Vec<Check> {
    let tests = sw::riscv_tests(root).unwrap_or_default();
    let embench = sw::embench(root).unwrap_or_default();
    let coremark = !sw::coremark(root).unwrap_or_default().is_empty();
    let liberty = synth::liberty(root);
    vec![
        optional(
            "riscv-tests",
            (!tests.is_empty()).then(|| format!("{} tests", tests.len())),
            "run by `cold test`; it brings Dhrystone too",
            "sw/fetch-riscv-tests.sh adds the official suite",
        ),
        optional(
            "coremark",
            coremark.then(|| "2K performance run".into()),
            "run by `cold bench` alongside sw/bench",
            "sw/fetch-coremark.sh adds the benchmark everyone quotes",
        ),
        optional(
            "embench",
            (!embench.is_empty()).then(|| format!("{} benchmarks", embench.len())),
            "run by `cold bench` as embench-<name>",
            "sw/fetch-embench.sh adds eighteen small real workloads",
        ),
        optional(
            "process",
            processes(root),
            "the geometry `cold place` puts the cells on",
            "`cold place` needs LEF and tracks too; synth/fetch-platform.sh nangate45 adds them",
        ),
        optional(
            "cell library",
            liberty.map(|l| l.file_name().unwrap_or_default().to_string_lossy().into_owned()),
            "area in square microns",
            "area in NAND2 equivalents; synth/fetch-liberty.sh adds one",
        ),
    ]
}

/// The platforms whose files are all on disk. A platform is not a name in
/// synth/platforms.toml -- it is the LEF, the tracks and the RC file the name
/// points at, and half of them is not a platform anyone can place on.
fn processes(root: &Path) -> Option<String> {
    let table = place::platforms(root).ok()?;
    let ready: Vec<&str> =
        table.values().filter(|p| p.missing(root).is_empty()).map(|p| p.name.as_str()).collect();
    (!ready.is_empty()).then(|| ready.join(", "))
}

fn optional(name: &str, found: Option<String>, here: &str, elsewhere: &str) -> Check {
    let (state, detail) = match found {
        Some(_) => (State::Ok, here),
        None => (State::Absent, elsewhere),
    };
    Check {
        name: name.to_string(),
        state,
        found: found.unwrap_or_else(|| "-".into()),
        detail: detail.to_string(),
    }
}

fn check(name: impl Into<String>, ok: bool, detail: impl Into<String>) -> Check {
    Check {
        name: name.into(),
        state: if ok { State::Ok } else { State::Broken },
        found: String::new(),
        detail: detail.into(),
    }
}

/// Bit index -> name, from the localparams in rtl/cold_defs.svh.
fn rtl_events(path: &Path) -> Result<Vec<(usize, String)>> {
    let text = fs::read(path)?;
    let mut out = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        let Some(rest) = t.strip_prefix("localparam int COLD_EV_") else { continue };
        let Some((name, value)) = rest.split_once('=') else { continue };
        let name = name.trim().to_lowercase();
        if name == "count" {
            continue;
        }
        // `= 3;  // the pipeline was thrown away`
        let value = value.split("//").next().unwrap_or("").trim().trim_end_matches(';');
        let Ok(index) = value.parse() else {
            return Err(Error::BadEventIndex { path: path.to_path_buf(), name });
        };
        out.push((index, name));
    }
    Ok(out)
}

/// Order of appearance in the kEvents table in sim/cold_events.h.
fn sim_events(path: &Path) -> Result<Vec<(usize, String)>> {
    let text = fs::read(path)?;
    let mut out = Vec::new();
    for line in text.lines() {
        let Some(rest) = line.trim().strip_prefix("{\"") else { continue };
        let Some(name) = rest.split('"').next() else { continue };
        out.push((out.len(), name.to_string()));
    }
    Ok(out)
}

pub fn events_agree(root: &Path) -> Check {
    let rtl = rtl_events(&root.join("rtl/cold_defs.svh"));
    let sim = sim_events(&root.join("sim/cold_events.h"));
    let (rtl, sim) = match (rtl, sim) {
        (Ok(rtl), Ok(sim)) => (rtl, sim),
        (Err(e), _) | (_, Err(e)) => return check("probe event table", false, e.to_string()),
    };

    if rtl.is_empty() || sim.is_empty() {
        return check("probe event table", false, "one of the two tables parsed as empty");
    }
    let mut rtl_sorted = rtl.clone();
    rtl_sorted.sort();

    let mut problems = Vec::new();
    for (i, (idx, name)) in rtl_sorted.iter().enumerate() {
        if *idx != i {
            problems.push(format!("rtl bit {idx} ({name}) is out of order or duplicated"));
        }
        match sim.get(i) {
            Some((_, sname)) if sname == name => {}
            Some((_, sname)) => {
                problems.push(format!("bit {i}: rtl says {name}, sim says {sname}"))
            }
            None => problems.push(format!("bit {i} ({name}) is missing from sim/cold_events.h")),
        }
    }
    for (_, name) in sim.iter().skip(rtl_sorted.len()) {
        problems.push(format!("sim has an extra event `{name}` the rtl never sets"));
    }

    if problems.is_empty() {
        check("probe event table", true, format!("{} events, rtl and sim agree", rtl.len()))
    } else {
        check("probe event table", false, problems.join("; "))
    }
}

/// Every core really does present the contract, and every variant's parameters
/// really do exist. Catches the typo in cores.toml that would otherwise be
/// reported as "no such parameter" three minutes into a sweep.
pub fn cores_declare_contract(root: &Path, cfg: &Config) -> Vec<Check> {
    let mut out = Vec::new();
    for core in &cfg.cores {
        let name = format!("core {}", core.name);
        let sources = match core.sources(root) {
            Ok(sources) => sources,
            Err(e) => {
                out.push(check(name, false, e.to_string()));
                continue;
            }
        };

        let Some(params) = top_parameters(&sources) else {
            out.push(check(name, false, format!("no `module cold_top` in {}", core.dir)));
            continue;
        };
        let unknown: Vec<String> = core
            .variants
            .iter()
            .flat_map(|v| v.params.keys().map(move |k| (v, k)))
            .filter(|(_, k)| !params.contains(*k))
            .map(|(v, k)| format!("{}/{}: no parameter `{k}` on cold_top", core.name, v.name))
            .collect();

        out.push(match unknown.is_empty() {
            true => check(
                name,
                true,
                format!("{} variants, {} parameters", core.variants.len(), params.len()),
            ),
            false => check(name, false, unknown.join("; ")),
        });
    }
    out
}

/// The parameters `cold_top` declares, or `None` if no source declares it.
/// Only the file that has the module counts: another module's parameters are
/// not the contract, and a variant cannot set them.
fn top_parameters(sources: &[std::path::PathBuf]) -> Option<BTreeSet<String>> {
    for source in sources {
        let Ok(text) = fs::read(source) else { continue };
        let mut lines =
            text.lines().map(str::trim).skip_while(|l| !l.starts_with("module cold_top"));
        if lines.next().is_none() {
            continue;
        }
        return Some(
            lines
                .filter_map(|l| l.strip_prefix("parameter "))
                .filter_map(|rest| rest.split('=').next()?.split_whitespace().last())
                .map(str::to_string)
                .collect(),
        );
    }
    None
}

// ---------------------------------------------------------------------------
// Tests
//
// The event table is the reason this file exists: it is written once in
// SystemVerilog and once in C++, and if the two ever disagree the harness keeps
// running and attributes cycles to the wrong event. So the interesting tests
// are the ones where the two tables drift, and what they assert is that the
// drift is caught rather than that the agreement is reported.
// ---------------------------------------------------------------------------
#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::Tree;

    const RTL: &str = "\
`ifndef COLD_DEFS_SVH
localparam int COLD_EV_IMEM_REQ = 0;  // an instruction was fetched
localparam int COLD_EV_DMEM_REQ = 1;
localparam int COLD_EV_FLUSH    = 2;  // the pipeline was thrown away
localparam int COLD_EV_COUNT    = 3;
`endif
";

    const SIM: &str = "\
static const Event kEvents[] = {
    {\"imem_req\", \"instruction fetches\"},
    {\"dmem_req\", \"data accesses\"},
    {\"flush\", \"pipeline flushes\"},
};
";

    fn root_with(rtl: &str, sim: &str) -> Tree {
        let t = Tree::new();
        t.write("rtl/cold_defs.svh", rtl);
        t.write("sim/cold_events.h", sim);
        t
    }

    #[test]
    fn rtl_events_read_indices_past_the_comments() -> Result<()> {
        let t = root_with(RTL, SIM);
        let events = rtl_events(&t.path().join("rtl/cold_defs.svh"))?;
        assert_eq!(
            events,
            [(0, "imem_req".to_string()), (1, "dmem_req".to_string()), (2, "flush".to_string())]
        );
        // COUNT is the width of the vector, not an event
        assert!(!events.iter().any(|(_, n)| n == "count"));
        Ok(())
    }

    #[test]
    fn sim_events_are_read_in_order() -> Result<()> {
        let t = root_with(RTL, SIM);
        let events = sim_events(&t.path().join("sim/cold_events.h"))?;
        assert_eq!(
            events.iter().map(|(_, n)| n.as_str()).collect::<Vec<_>>(),
            ["imem_req", "dmem_req", "flush"]
        );
        Ok(())
    }

    #[test]
    fn agreeing_tables_pass() {
        let c = events_agree(root_with(RTL, SIM).path());
        assert!(c.ok(), "{}", c.detail);
        assert!(c.detail.contains('3'), "{}", c.detail);
    }

    /// The failure this check exists for: someone inserts an event in the
    /// middle of one table. Every counter after it then belongs to the wrong
    /// name, and every number the harness prints is quietly wrong.
    #[test]
    fn an_event_inserted_in_the_middle_is_caught() {
        let t = root_with(
            "\
localparam int COLD_EV_IMEM_REQ = 0;
localparam int COLD_EV_STALL    = 1;
localparam int COLD_EV_DMEM_REQ = 2;
localparam int COLD_EV_FLUSH    = 3;
localparam int COLD_EV_COUNT    = 4;
",
            SIM,
        );
        let c = events_agree(t.path());
        assert!(!c.ok());
        assert!(c.detail.contains("rtl says stall, sim says dmem_req"), "{}", c.detail);
    }

    #[test]
    fn an_event_only_the_simulator_knows_is_caught() {
        let sim = SIM.replace("};", "    {\"branch\", \"branches\"},\n};");
        let c = events_agree(root_with(RTL, &sim).path());
        assert!(!c.ok());
        assert!(c.detail.contains("extra event `branch`"), "{}", c.detail);
    }

    #[test]
    fn a_bit_the_simulator_never_names_is_caught() {
        let rtl = RTL.replace(
            "COLD_EV_COUNT    = 3",
            "COLD_EV_BRANCH   = 3;\nlocalparam int COLD_EV_COUNT = 4",
        );
        let c = events_agree(root_with(&rtl, SIM).path());
        assert!(!c.ok());
        assert!(c.detail.contains("missing from sim"), "{}", c.detail);
    }

    #[test]
    fn a_gap_in_the_rtl_indices_is_caught() {
        let rtl = RTL.replace("COLD_EV_FLUSH    = 2", "COLD_EV_FLUSH    = 7");
        let c = events_agree(root_with(&rtl, SIM).path());
        assert!(!c.ok());
        assert!(c.detail.contains("out of order or duplicated"), "{}", c.detail);
    }

    #[test]
    fn a_missing_table_is_a_failure_rather_than_a_pass() {
        assert!(!events_agree(Tree::new().path()).ok());
    }

    // ---- the core contract ------------------------------------------------

    fn cfg(text: &str) -> Config {
        toml::from_str(text).unwrap()
    }

    const CORES: &str = r#"
        [[core]]
        name = "frost"
        dir = "rtl/frost"
        [[core.variant]]
        name = "base"
        default = true
        [[core.variant]]
        name = "wide"
        params = { FETCH_WIDTH = 2 }
    "#;

    const TOP: &str = "\
module cold_top #(
    parameter int FETCH_WIDTH = 1,
    parameter int MULDIV = 1
) (
    input logic clk
);
endmodule
";

    #[test]
    fn a_core_that_presents_the_contract_passes() {
        let t = Tree::new();
        t.write("rtl/frost/cold_top.sv", TOP);
        let checks = cores_declare_contract(t.path(), &cfg(CORES));
        assert_eq!(checks.len(), 1);
        assert!(checks[0].ok(), "{}", checks[0].detail);
        assert!(checks[0].detail.contains("2 variants"), "{}", checks[0].detail);
    }

    /// A typo in cores.toml is otherwise reported by Verilator three minutes
    /// into a sweep, as "no such parameter".
    #[test]
    fn a_variant_that_sets_a_parameter_nobody_declares_is_caught() {
        let t = Tree::new();
        t.write("rtl/frost/cold_top.sv", TOP);
        let bad = CORES.replace("FETCH_WIDTH = 2", "FETCH_WIDHT = 2");
        let checks = cores_declare_contract(t.path(), &cfg(&bad));
        assert!(!checks[0].ok());
        assert!(checks[0].detail.contains("no parameter `FETCH_WIDHT`"), "{}", checks[0].detail);
    }

    #[test]
    fn a_core_without_cold_top_is_caught() {
        let t = Tree::new();
        t.write("rtl/frost/something.sv", "module something; endmodule\n");
        let checks = cores_declare_contract(t.path(), &cfg(CORES));
        assert!(!checks[0].ok());
        assert!(checks[0].detail.contains("no `module cold_top`"), "{}", checks[0].detail);
    }

    #[test]
    fn a_core_whose_directory_is_missing_is_caught() {
        let checks = cores_declare_contract(Tree::new().path(), &cfg(CORES));
        assert!(!checks[0].ok());
        assert!(checks[0].detail.contains("rtl/frost"), "{}", checks[0].detail);
    }
}
