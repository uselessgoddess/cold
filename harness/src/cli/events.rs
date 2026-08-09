//! The probe counters, printed.
//!
//! They answer the question a cycle count only raises. `cold compare` says an
//! idea cost 4% more cycles; these say the branch predictor missed twice as
//! often, which is the sentence an experiment is actually looking for.

use std::path::Path;

use cold::report::{Table, num};
use cold::sim::{self, Counters};

/// A share of a whole, or a dash when there is no whole to be a share of.
fn per(value: u64, of: u64, scale: f64, unit: &str) -> String {
    match of {
        0 => "-".to_string(),
        _ => format!("{:.1}{unit}", value as f64 * scale / of as f64),
    }
}

/// Two tables, because the two kinds of counter answer different questions: a
/// stall is a number of cycles and reads as a share of the run, while a retired
/// multiply is a number of instructions and reads per thousand of them.
pub fn one_run(root: &Path, c: &Counters, scope: &str) {
    let events = sim::event_table(root);
    if events.is_empty() {
        return;
    }
    let share = |v: u64, of: u64| per(v, of, 100.0, "%");

    println!("\nwhere the cycles went ({scope}, {} cycles)", num(c.cycles));
    let mut table =
        Table::new(&["cycles lost to", "cycles", "share", "what it counts"]).left_align(3);
    let mut accounted = 0;
    for e in events.iter().filter(|e| e.is_cycle) {
        accounted += c.event(&e.name);
        table.row(&[
            e.name.clone(),
            num(c.event(&e.name)),
            share(c.event(&e.name), c.cycles),
            e.help.clone(),
        ]);
    }
    table.rule();
    // Not a total: a cycle can be lost to two things at once, and the cycles
    // that were not lost to anything are the ones that retired an instruction.
    table.row(&[
        "sum".to_string(),
        num(accounted),
        share(accounted, c.cycles),
        "one cycle can be lost to two things at once".to_string(),
    ]);
    table.print();

    println!("\nwhat retired ({scope}, {} instructions)", num(c.instret));
    let mut table = Table::new(&["event", "count", "per 1k insn", "what it counts"]).left_align(3);
    for e in events.iter().filter(|e| !e.is_cycle) {
        table.row(&[
            e.name.clone(),
            num(c.event(&e.name)),
            per(c.event(&e.name), c.instret, 1000.0, ""),
            e.help.clone(),
        ]);
    }
    table.print();

    if c.event("branch") > 0 {
        println!(
            "\nbranches: {} taken, {} mispredicted ({} of them)",
            share(c.event("branch_taken"), c.event("branch")),
            num(c.event("branch_miss")),
            share(c.event("branch_miss"), c.event("branch")),
        );
    }
}

/// The same counters over several runs: one row per program or per variant, one
/// column per event that ever fired. Wide, and the only way to see that an idea
/// helped four benchmarks and hurt six.
pub fn table(root: &Path, first_column: &str, rows: &[(String, Counters)]) {
    let events = sim::event_table(root);
    if events.is_empty() || rows.is_empty() {
        return;
    }
    // A column of zeroes says nothing and costs the width that a column with
    // something in it needs.
    let live: Vec<&sim::Event> =
        events.iter().filter(|e| rows.iter().any(|(_, c)| c.event(&e.name) > 0)).collect();

    let mut headers = vec![first_column, "cycles", "instret"];
    headers.extend(live.iter().map(|e| e.name.as_str()));
    let mut table = Table::new(&headers);
    for (name, c) in rows {
        let mut cells = vec![name.clone(), num(c.cycles), num(c.instret)];
        cells.extend(live.iter().map(|e| num(c.event(&e.name))));
        table.row(&cells);
    }
    println!("\nprobe counters:\n");
    table.print();

    let cycles: Vec<&str> = live.iter().filter(|e| e.is_cycle).map(|e| e.name.as_str()).collect();
    if !cycles.is_empty() {
        println!("\n{} are cycles lost; the rest are things that happened.", cycles.join(", "));
    }
}
