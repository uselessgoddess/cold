//! `cold doctor`: everything that has to be true before a number is worth
//! believing, checked in one place.
//!
//! The tool probes are in toolchain.rs because they actually compile things.
//! What lives here is the consistency checking: the event table is written
//! twice, once in SystemVerilog and once in C++, and if the two ever drift the
//! harness would keep running and quietly attribute cycles to the wrong event.
//! That is precisely the failure a harness must not have.

use std::path::Path;

use crate::config::Config;
use crate::toolchain;

pub struct Check {
    pub name: String,
    pub ok: bool,
    pub detail: String,
}

fn check(name: impl Into<String>, ok: bool, detail: impl Into<String>) -> Check {
    Check { name: name.into(), ok, detail: detail.into() }
}

/// Bit index -> name, from the localparams in rtl/cold_defs.svh.
fn rtl_events(path: &Path) -> Result<Vec<(usize, String)>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut out = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        let Some(rest) = t.strip_prefix("localparam int COLD_EV_") else { continue };
        let Some((name, value)) = rest.split_once('=') else { continue };
        let name = name.trim().to_lowercase();
        if name == "count" {
            continue;
        }
        let value = value.trim().trim_end_matches(';');
        let value = value.split("//").next().unwrap_or("").trim().trim_end_matches(';');
        let Ok(idx) = value.parse::<usize>() else {
            return Err(format!("cannot read the index of COLD_EV_{name} in {}", path.display()));
        };
        out.push((idx, name));
    }
    Ok(out)
}

/// Order of appearance in the kEvents table in sim/cold_events.h.
fn sim_events(path: &Path) -> Result<Vec<(usize, String)>, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut out = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        if !t.starts_with("{\"") {
            continue;
        }
        let Some(name) = t[2..].split('"').next() else { continue };
        out.push((out.len(), name.to_string()));
    }
    Ok(out)
}

pub fn events_agree(root: &Path) -> Check {
    let rtl_path = root.join("rtl/cold_defs.svh");
    let sim_path = root.join("sim/cold_events.h");
    let (rtl, sim) = match (rtl_events(&rtl_path), sim_events(&sim_path)) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(e), _) | (_, Err(e)) => return check("probe event table", false, e),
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
    if sim.len() > rtl_sorted.len() {
        for (_, name) in &sim[rtl_sorted.len()..] {
            problems.push(format!("sim has an extra event `{name}` the rtl never sets"));
        }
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
        let sources = match core.sources(root) {
            Ok(s) => s,
            Err(e) => {
                out.push(check(format!("core {}", core.name), false, format!("{}: {e}", core.dir)));
                continue;
            }
        };
        let mut declares = false;
        let mut params = std::collections::BTreeSet::new();
        for s in &sources {
            let Ok(text) = std::fs::read_to_string(s) else { continue };
            for line in text.lines() {
                let t = line.trim();
                if t.starts_with("module cold_top") {
                    declares = true;
                }
                if declares {
                    if let Some(rest) = t.strip_prefix("parameter ") {
                        if let Some(name) = rest.split('=').next() {
                            if let Some(word) = name.split_whitespace().last() {
                                params.insert(word.to_string());
                            }
                        }
                    }
                }
            }
            if declares {
                // parameters only count if they are on cold_top itself
                break;
            }
        }

        if !declares {
            out.push(check(
                format!("core {}", core.name),
                false,
                format!("no `module cold_top` in {}", core.dir),
            ));
            continue;
        }

        let mut bad = Vec::new();
        for v in &core.variants {
            for k in v.params.keys() {
                if !params.contains(k) {
                    bad.push(format!("{}/{}: no parameter `{k}` on cold_top", core.name, v.name));
                }
            }
        }
        if bad.is_empty() {
            out.push(check(
                format!("core {}", core.name),
                true,
                format!("{} variants, {} parameters", core.variants.len(), params.len()),
            ));
        } else {
            out.push(check(format!("core {}", core.name), false, bad.join("; ")));
        }
    }
    out
}

pub fn run(root: &Path, cfg: &Config) -> bool {
    let tmp = root.join("build/doctor");
    println!("tools");
    let mut ok = true;
    for p in toolchain::probe_all(&tmp) {
        ok &= p.ok();
        let mark = match (p.found.is_some(), p.required) {
            (true, _) => "ok",
            (false, true) => "MISSING",
            (false, false) => "absent",
        };
        let found = p.found.clone().unwrap_or_default();
        let detail = if p.version.is_empty() { p.note.clone() } else { p.version.clone() };
        println!("  {mark:<8} {:<18} {found:<24} {detail}", p.tool);
        if p.found.is_none() && !p.note.is_empty() && !p.version.is_empty() {
            println!("  {:<8} {:<18} {}", "", "", p.note);
        }
    }

    // Also optional, also never a failure, and also worth saying: without it
    // `cold test` only runs the tests we wrote for ourselves.
    let rvt = crate::sw::riscv_tests(root).unwrap_or_default();
    if rvt.is_empty() {
        println!(
            "  {:<8} {:<18} {:<24} sw/fetch-riscv-tests.sh adds the official suite",
            "absent", "riscv-tests", "-"
        );
    } else {
        println!(
            "  {:<8} {:<18} {:<24} run by `cold test`; it brings Dhrystone too",
            "ok",
            "riscv-tests",
            format!("{} tests", rvt.len())
        );
    }

    // Same again for the one benchmark in here that came from outside.
    if crate::sw::coremark(root).unwrap_or_default().is_empty() {
        println!(
            "  {:<8} {:<18} {:<24} sw/fetch-coremark.sh adds the benchmark everyone quotes",
            "absent", "coremark", "-"
        );
    } else {
        println!(
            "  {:<8} {:<18} {:<24} run by `cold bench` alongside sw/bench",
            "ok", "coremark", "2K performance run"
        );
    }

    // And the suite that is a suite, which is the one worth having when an idea
    // is supposed to help everything rather than one loop.
    let emb = crate::sw::embench(root).unwrap_or_default();
    if emb.is_empty() {
        println!(
            "  {:<8} {:<18} {:<24} sw/fetch-embench.sh adds eighteen small real workloads",
            "absent", "embench", "-"
        );
    } else {
        println!(
            "  {:<8} {:<18} {:<24} run by `cold bench` as embench-<name>",
            "ok",
            "embench",
            format!("{} benchmarks", emb.len())
        );
    }

    // Optional, and never a failure: the harness reports area either way, in
    // different units. Worth saying which, since the number moves when it changes.
    match crate::synth::liberty(root) {
        Some(l) => println!(
            "  {:<8} {:<18} {:<24} area in square microns",
            "ok",
            "cell library",
            l.file_name().unwrap_or_default().to_string_lossy()
        ),
        None => println!(
            "  {:<8} {:<18} {:<24} area in NAND2 equivalents; synth/fetch-liberty.sh adds one",
            "absent", "cell library", "-"
        ),
    }

    println!("\nrepository");
    let mut checks = vec![events_agree(root)];
    checks.extend(cores_declare_contract(root, cfg));
    for c in &checks {
        let mark = if c.ok { "ok" } else { "BROKEN" };
        if !c.ok {
            ok = false;
        }
        println!("  {mark:<8} {:<18} {}", c.name, c.detail);
    }

    println!();
    if ok {
        println!("everything the harness needs is here.");
    } else {
        println!("fix the lines above before trusting a number out of this harness.");
    }
    ok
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
    use crate::testutil::TempDir;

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

    fn root_with(rtl: &str, sim: &str) -> TempDir {
        let t = TempDir::new("doctor");
        t.write("rtl/cold_defs.svh", rtl);
        t.write("sim/cold_events.h", sim);
        t
    }

    #[test]
    fn rtl_events_read_indices_past_the_comments() {
        let t = root_with(RTL, SIM);
        let ev = rtl_events(&t.path().join("rtl/cold_defs.svh")).expect("parses");
        assert_eq!(
            ev,
            vec![
                (0, "imem_req".to_string()),
                (1, "dmem_req".to_string()),
                (2, "flush".to_string())
            ]
        );
        // COUNT is the width of the vector, not an event
        assert!(!ev.iter().any(|(_, n)| n == "count"));
    }

    #[test]
    fn sim_events_are_read_in_order() {
        let t = root_with(RTL, SIM);
        let ev = sim_events(&t.path().join("sim/cold_events.h")).expect("parses");
        assert_eq!(
            ev.iter().map(|(_, n)| n.as_str()).collect::<Vec<_>>(),
            ["imem_req", "dmem_req", "flush"]
        );
    }

    #[test]
    fn agreeing_tables_pass() {
        let t = root_with(RTL, SIM);
        let c = events_agree(t.path());
        assert!(c.ok, "{}", c.detail);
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
        assert!(!c.ok);
        assert!(c.detail.contains("rtl says stall, sim says dmem_req"), "{}", c.detail);
    }

    #[test]
    fn an_event_only_the_simulator_knows_is_caught() {
        let sim = SIM.replace("};", "    {\"branch\", \"branches\"},\n};");
        let c = events_agree(root_with(RTL, &sim).path());
        assert!(!c.ok);
        assert!(c.detail.contains("extra event `branch`"), "{}", c.detail);
    }

    #[test]
    fn a_bit_the_simulator_never_names_is_caught() {
        let rtl = RTL.replace(
            "COLD_EV_COUNT    = 3",
            "COLD_EV_BRANCH   = 3;\nlocalparam int COLD_EV_COUNT = 4",
        );
        let c = events_agree(root_with(&rtl, SIM).path());
        assert!(!c.ok);
        assert!(c.detail.contains("missing from sim"), "{}", c.detail);
    }

    #[test]
    fn a_gap_in_the_rtl_indices_is_caught() {
        let rtl = RTL.replace("COLD_EV_FLUSH    = 2", "COLD_EV_FLUSH    = 7");
        let c = events_agree(root_with(&rtl, SIM).path());
        assert!(!c.ok);
        assert!(c.detail.contains("out of order or duplicated"), "{}", c.detail);
    }

    #[test]
    fn a_missing_table_is_a_failure_rather_than_a_pass() {
        let t = TempDir::new("doctor-empty");
        let c = events_agree(t.path());
        assert!(!c.ok);
    }

    // ---- the core contract ------------------------------------------------

    fn cfg(toml_text: &str) -> Config {
        toml::from_str(toml_text).expect("test config parses")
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
        let t = TempDir::new("contract");
        t.write("rtl/frost/cold_top.sv", TOP);
        let checks = cores_declare_contract(t.path(), &cfg(CORES));
        assert_eq!(checks.len(), 1);
        assert!(checks[0].ok, "{}", checks[0].detail);
        assert!(checks[0].detail.contains("2 variants"), "{}", checks[0].detail);
    }

    /// A typo in cores.toml is otherwise reported by Verilator three minutes
    /// into a sweep, as "no such parameter".
    #[test]
    fn a_variant_that_sets_a_parameter_nobody_declares_is_caught() {
        let t = TempDir::new("contract-typo");
        t.write("rtl/frost/cold_top.sv", TOP);
        let bad = CORES.replace("FETCH_WIDTH = 2", "FETCH_WIDHT = 2");
        let checks = cores_declare_contract(t.path(), &cfg(&bad));
        assert!(!checks[0].ok);
        assert!(checks[0].detail.contains("no parameter `FETCH_WIDHT`"), "{}", checks[0].detail);
    }

    #[test]
    fn a_core_without_cold_top_is_caught() {
        let t = TempDir::new("contract-notop");
        t.write("rtl/frost/something.sv", "module something; endmodule\n");
        let checks = cores_declare_contract(t.path(), &cfg(CORES));
        assert!(!checks[0].ok);
        assert!(checks[0].detail.contains("no `module cold_top`"), "{}", checks[0].detail);
    }

    #[test]
    fn a_core_whose_directory_is_missing_is_caught() {
        let t = TempDir::new("contract-nodir");
        let checks = cores_declare_contract(t.path(), &cfg(CORES));
        assert!(!checks[0].ok);
        assert!(checks[0].detail.contains("rtl/frost"), "{}", checks[0].detail);
    }
}
