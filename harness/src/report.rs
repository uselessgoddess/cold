//! Turning counters into the six numbers the harness exists to show, and
//! printing tables that line up.
//!
//! The distinction that matters, and that every table repeats in its footer:
//!
//!   counted    cycles, instructions, IPC, and every event counter. Exact.
//!   synthesised area and logic depth. Real yosys output.
//!   modelled   frequency, wall-clock time, energy. Linear functions of the
//!              two above, with coefficients from cores.toml.
//!
//! A core that runs fewer cycles is not automatically faster: it may have a
//! longer critical path and take more nanoseconds per cycle, which is exactly
//! the trade a wider machine makes. `est_ns` is the column that settles it.

use crate::config::Energy;
use crate::sim::Counters;
use crate::synth::SynthResult;

/// What one program on one variant cost, once the models have been applied.
pub struct Estimate {
    pub cycles: u64,
    pub instret: u64,
    pub ipc: f64,
    /// Estimated seconds on real silicon, from cycles and the frequency model.
    pub est_ns: Option<f64>,
    pub freq_mhz: Option<f64>,
    /// Estimated energy in nanojoules.
    pub energy_nj: Option<f64>,
    pub area_ge: Option<f64>,
}

pub fn estimate(c: &Counters, synth: Option<&SynthResult>, energy: &Energy) -> Estimate {
    let freq = synth.map(|s| s.est_freq_mhz).filter(|f| *f > 0.0);
    let est_ns = freq.map(|f| c.cycles as f64 * 1000.0 / f);

    let energy_nj = synth.map(|s| {
        let dynamic = c.instret as f64 * energy.pj_per_instret
            + c.event("imem_req") as f64 * energy.pj_per_imem_req
            + c.event("dmem_req") as f64 * energy.pj_per_dmem_req
            + c.event("mul") as f64 * energy.pj_per_mul
            + c.event("stall_muldiv") as f64 * energy.pj_per_div
            + c.event("flush") as f64 * energy.pj_per_flush;
        // The clock tree and leakage bill runs whether or not the core retires
        // anything, which is what makes a stall expensive twice over.
        let static_pj = c.cycles as f64 * s.area_kge() * energy.pj_per_kge_cycle;
        (dynamic + static_pj) / 1000.0
    });

    Estimate {
        cycles: c.cycles,
        instret: c.instret,
        ipc: c.ipc,
        est_ns,
        freq_mhz: freq,
        energy_nj,
        area_ge: synth.map(|s| s.area_ge),
    }
}

// ---------------------------------------------------------------------------
// A table that lines up without a dependency.
// ---------------------------------------------------------------------------

pub struct Table {
    headers: Vec<String>,
    rows: Vec<Vec<String>>,
    /// Right-align everything but the first column, which is a name.
    left: Vec<bool>,
}

impl Table {
    pub fn new(headers: &[&str]) -> Table {
        let left: Vec<bool> = headers.iter().enumerate().map(|(i, _)| i == 0).collect();
        Table { headers: headers.iter().map(|s| s.to_string()).collect(), rows: Vec::new(), left }
    }

    /// For a table of words rather than numbers.
    pub fn left_align_all(mut self) -> Table {
        self.left.iter_mut().for_each(|l| *l = true);
        self
    }

    /// For the one column of prose at the end of a table of numbers.
    pub fn left_align(mut self, col: usize) -> Table {
        if let Some(l) = self.left.get_mut(col) {
            *l = true;
        }
        self
    }

    pub fn row<S: AsRef<str>>(&mut self, cells: &[S]) {
        self.rows.push(cells.iter().map(|c| c.as_ref().to_string()).collect());
    }

    pub fn rule(&mut self) {
        self.rows.push(vec!["\x00".to_string()]);
    }

    pub fn print(&self) {
        println!("{}", self.render());
    }

    /// The table as text. `print` is the whole caller; it exists separately so
    /// that a test can check the alignment rather than a person having to.
    pub fn render(&self) -> String {
        let n = self.headers.len();
        let mut w: Vec<usize> = self.headers.iter().map(|h| display_width(h)).collect();
        for r in &self.rows {
            if r.first().map(|c| c == "\x00").unwrap_or(false) {
                continue;
            }
            for (i, c) in r.iter().enumerate().take(n) {
                w[i] = w[i].max(display_width(c));
            }
        }

        let line = |cells: &[String]| {
            let mut s = String::new();
            for (i, width) in w.iter().enumerate().take(n) {
                let cell = cells.get(i).map(|c| c.as_str()).unwrap_or("");
                if i > 0 {
                    s.push_str("  ");
                }
                s.push_str(&pad(cell, *width, self.left[i]));
            }
            s.trim_end().to_string()
        };

        let rule = w.iter().map(|x| "-".repeat(*x)).collect::<Vec<_>>().join("  ");
        let mut out = vec![line(&self.headers), rule.clone()];
        for r in &self.rows {
            if r.first().map(|c| c == "\x00").unwrap_or(false) {
                out.push(rule.clone());
            } else {
                out.push(line(r));
            }
        }
        out.join("\n")
    }
}

fn display_width(s: &str) -> usize {
    s.chars().count()
}

fn pad(s: &str, w: usize, left: bool) -> String {
    let pad = w.saturating_sub(display_width(s));
    if left {
        format!("{s}{}", " ".repeat(pad))
    } else {
        format!("{}{s}", " ".repeat(pad))
    }
}

// ---------------------------------------------------------------------------
// Formatting helpers, so every table renders a number the same way.
// ---------------------------------------------------------------------------

pub fn num(v: u64) -> String {
    let s = v.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

/// A ratio against a baseline, written the way a person reads it: 1.24x faster
/// is "1.24x", 20% slower is "0.80x", and identical is a quiet "=".
pub fn ratio(value: f64, base: f64) -> String {
    if base == 0.0 || value == 0.0 {
        return "-".into();
    }
    let r = base / value;
    if (r - 1.0).abs() < 0.0005 {
        "=".into()
    } else {
        format!("{r:.3}x")
    }
}

pub fn si_time(ns: f64) -> String {
    if ns >= 1e9 {
        format!("{:.3} s", ns / 1e9)
    } else if ns >= 1e6 {
        format!("{:.3} ms", ns / 1e6)
    } else if ns >= 1e3 {
        format!("{:.3} us", ns / 1e3)
    } else {
        format!("{ns:.1} ns")
    }
}

pub fn si_energy(nj: f64) -> String {
    if nj >= 1e6 {
        format!("{:.3} mJ", nj / 1e6)
    } else if nj >= 1e3 {
        format!("{:.3} uJ", nj / 1e3)
    } else {
        format!("{nj:.2} nJ")
    }
}

pub const MODEL_FOOTNOTE: &str = "counted: cycles, instret, ipc.  synthesised: area, depth.  \
     modelled: mhz, time, energy (see cores.toml).";

// ---------------------------------------------------------------------------
// Tests
//
// The models are three lines of arithmetic, and three lines of arithmetic are
// exactly the kind of thing that silently changes meaning when someone edits
// the units. These pin the numbers down: an energy figure computed by hand from
// the coefficients in cores.toml, a frequency that turns cycles into
// nanoseconds, and a ratio that reads the direction a person expects.
// ---------------------------------------------------------------------------
#[cfg(test)]
mod tests {
    use super::*;
    use crate::synth::SynthResult;
    use std::collections::BTreeMap;

    fn counters(cycles: u64, instret: u64, events: &[(&str, u64)]) -> Counters {
        Counters {
            cycles,
            instret,
            ipc: instret as f64 / cycles as f64,
            host_seconds: 0.0,
            host_khz: 0.0,
            events: events.iter().map(|(k, v)| (k.to_string(), *v)).collect(),
        }
    }

    fn synth(area_ge: f64, freq_mhz: f64) -> SynthResult {
        SynthResult {
            core: "frost".into(),
            variant: "base".into(),
            cells: 0,
            flops: 0,
            area_ge,
            area_um2: None,
            library: None,
            depth: 91,
            est_freq_mhz: freq_mhz,
            cell_counts: BTreeMap::new(),
            unknown_cells: Vec::new(),
        }
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-6
    }

    #[test]
    fn counted_numbers_pass_straight_through() {
        let c = counters(1000, 800, &[]);
        let e = estimate(&c, None, &Energy::default());
        assert_eq!(e.cycles, 1000);
        assert_eq!(e.instret, 800);
        assert!(close(e.ipc, 0.8));
    }

    /// Without synthesis there is no frequency, and without a frequency there
    /// is no wall clock and no energy. They are absent rather than zero.
    #[test]
    fn nothing_is_modelled_without_synthesis() {
        let e = estimate(&counters(1000, 800, &[]), None, &Energy::default());
        assert_eq!(e.est_ns, None);
        assert_eq!(e.freq_mhz, None);
        assert_eq!(e.energy_nj, None);
        assert_eq!(e.area_ge, None);
    }

    #[test]
    fn seconds_come_from_cycles_and_frequency() {
        let s = synth(10_000.0, 500.0);
        let e = estimate(&counters(1000, 800, &[]), Some(&s), &Energy::default());
        // a thousand cycles at 500MHz is two microseconds
        assert!(close(e.est_ns.expect("nanoseconds"), 2000.0));
        assert_eq!(e.freq_mhz, Some(500.0));
    }

    /// The point of the whole harness, in one assertion: the core that runs
    /// fewer cycles is not automatically the faster one.
    #[test]
    fn fewer_cycles_can_still_be_slower() {
        let big = synth(20_000.0, 300.0);
        let small = synth(10_000.0, 600.0);
        let big_e = estimate(&counters(700, 700, &[]), Some(&big), &Energy::default());
        let small_e = estimate(&counters(1000, 800, &[]), Some(&small), &Energy::default());
        assert!(big_e.cycles < small_e.cycles);
        assert!(big_e.est_ns > small_e.est_ns, "the wider core takes longer in nanoseconds");
    }

    /// Hand-computed from the defaults in config.rs, which are the numbers
    /// cores.toml ships: 800 instructions, 1000 imem and 200 dmem requests, 10
    /// multiplies, 5 stalled divide cycles, 20 flushes, over 1000 cycles of a
    /// 10 kGE core. 19920pJ of switching plus 6000pJ of clock and leakage.
    #[test]
    fn energy_is_switching_plus_the_clock_tree() {
        let c = counters(
            1000,
            800,
            &[
                ("imem_req", 1000),
                ("dmem_req", 200),
                ("mul", 10),
                ("stall_muldiv", 5),
                ("flush", 20),
            ],
        );
        let e = estimate(&c, Some(&synth(10_000.0, 500.0)), &Energy::default());
        assert!(close(e.energy_nj.expect("energy"), 25.92), "{:?}", e.energy_nj);
    }

    /// A stalled cycle retires nothing and still pays for the clock tree, which
    /// is what makes a stall expensive twice over.
    #[test]
    fn a_stalled_cycle_still_costs_energy() {
        let s = synth(10_000.0, 500.0);
        let busy = estimate(&counters(1000, 800, &[]), Some(&s), &Energy::default());
        let stalled = estimate(&counters(2000, 800, &[]), Some(&s), &Energy::default());
        assert!(stalled.energy_nj > busy.energy_nj);
    }

    /// yosys that never reached `ltp` leaves no frequency, but the area it did
    /// measure is still real, so the energy model still applies.
    #[test]
    fn area_without_a_frequency_still_gives_energy() {
        let e =
            estimate(&counters(1000, 800, &[]), Some(&synth(10_000.0, 0.0)), &Energy::default());
        assert_eq!(e.freq_mhz, None);
        assert_eq!(e.est_ns, None);
        assert!(e.energy_nj.is_some());
        assert_eq!(e.area_ge, Some(10_000.0));
    }

    #[test]
    fn numbers_are_grouped_in_threes() {
        assert_eq!(num(0), "0");
        assert_eq!(num(12), "12");
        assert_eq!(num(999), "999");
        assert_eq!(num(1_000), "1 000");
        assert_eq!(num(1_234_567), "1 234 567");
        assert_eq!(num(u64::MAX), "18 446 744 073 709 551 615");
    }

    /// `ratio(value, base)` is base/value, because every column it is used on
    /// is a cost: 800 cycles against a 1000-cycle baseline is 1.25x faster.
    #[test]
    fn ratios_read_in_the_direction_a_person_expects() {
        assert_eq!(ratio(800.0, 1000.0), "1.250x");
        assert_eq!(ratio(1250.0, 1000.0), "0.800x");
        assert_eq!(ratio(1000.0, 1000.0), "=");
        assert_eq!(ratio(1000.4, 1000.0), "=", "differences under a twentieth of a percent");
        assert_eq!(ratio(0.0, 1000.0), "-");
        assert_eq!(ratio(1000.0, 0.0), "-");
    }

    #[test]
    fn si_units_switch_at_the_thousand() {
        assert_eq!(si_time(999.4), "999.4 ns");
        assert_eq!(si_time(1_500.0), "1.500 us");
        assert_eq!(si_time(1_500_000.0), "1.500 ms");
        assert_eq!(si_time(2.5e9), "2.500 s");
        assert_eq!(si_energy(25.92), "25.92 nJ");
        assert_eq!(si_energy(1_500.0), "1.500 uJ");
        assert_eq!(si_energy(2.5e6), "2.500 mJ");
    }

    #[test]
    fn tables_line_up() {
        let mut t = Table::new(&["program", "cycles"]);
        t.row(&["sieve", "3 270 931"]);
        t.rule();
        t.row(&["qsort", "295"]);
        assert_eq!(
            t.render(),
            "program     cycles\n\
             -------  ---------\n\
             sieve    3 270 931\n\
             -------  ---------\n\
             qsort          295"
        );
    }

    #[test]
    fn a_table_of_words_can_be_left_aligned() {
        let mut t = Table::new(&["variant", "what it changes"]).left_align_all();
        t.row(&["base", "nothing"]);
        assert_eq!(t.render().lines().last().unwrap(), "base     nothing");
    }
}
