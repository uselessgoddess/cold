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

    pub fn row<S: AsRef<str>>(&mut self, cells: &[S]) {
        self.rows.push(cells.iter().map(|c| c.as_ref().to_string()).collect());
    }

    pub fn rule(&mut self) {
        self.rows.push(vec!["\x00".to_string()]);
    }

    pub fn print(&self) {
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

        println!("{}", line(&self.headers));
        println!("{}", w.iter().map(|x| "-".repeat(*x)).collect::<Vec<_>>().join("  "));
        for r in &self.rows {
            if r.first().map(|c| c == "\x00").unwrap_or(false) {
                println!("{}", w.iter().map(|x| "-".repeat(*x)).collect::<Vec<_>>().join("  "));
            } else {
                println!("{}", line(r));
            }
        }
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
