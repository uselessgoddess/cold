//! `cold place`: what the design costs once it is a chip.
//!
//! `cold synth` maps the RTL to gates and adds up what the library charges for
//! them. That number is honest and incomplete: it is the cells, and a chip is
//! cells plus the room between them, plus a clock tree that did not exist in
//! the netlist, plus wires whose delay is most of the critical path at 45nm.
//! This module hands the mapped netlist to OpenROAD, which floorplans it,
//! places it, builds the clock tree, routes it, and then answers with numbers
//! that were measured on a layout rather than modelled: die area, the area the
//! cells actually occupy, worst slack against a real clock, and power.
//!
//! Two things make it possible to do that in one command. The first is that
//! the process-specific names live in synth/platforms.toml and the files come
//! from synth/fetch-platform.sh, so nothing has to be configured. The second is
//! that `cold_top`'s ports are fixed by the harness -- clock, reset, two memory
//! handshakes and the probe bus -- so the constraints can be generated instead
//! of written, and every core in this repository is constrained the same way.
//!
//! What is measured and what is assumed, in the order the table prints them:
//! die and core area, cell area, and instance count are the layout's own; worst
//! slack is OpenSTA's, over placement-and-global-route parasitics rather than a
//! model of depth; fmax follows from the slack against the period that was
//! asked for; power is OpenSTA's estimate at a default switching activity,
//! which is the one number here that does not know what the design is running.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::config::{Core, Variant};
use crate::{Error, Result, cmd, fs, synth};

/// A process, in the words OpenROAD needs. Read from synth/platforms.toml;
/// see that file for why every field is a name rather than a choice.
#[derive(Debug, Clone, Deserialize)]
pub struct Platform {
    #[serde(skip)]
    pub name: String,
    #[serde(default)]
    pub desc: String,
    pub liberty: String,
    pub tech_lef: String,
    pub cell_lef: String,
    pub tracks: String,
    pub rc: String,
    pub site: String,
    pub driving_cell: String,
    pub tie_high: String,
    pub tie_low: String,
    pub tap_cell: String,
    pub tap_distance: f64,
    pub place_density: f64,
    pub clock_buffers: Vec<String>,
    pub fill_cells: Vec<String>,
    pub dont_use: Vec<String>,
    pub pin_layers: PinLayers,
    pub route_layers: RouteLayers,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PinLayers {
    pub horizontal: String,
    pub vertical: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RouteLayers {
    pub min: String,
    pub max: String,
    pub clock: String,
}

impl Platform {
    /// The geometry, next to the liberty that priced the cells.
    pub fn dir(&self, root: &Path) -> PathBuf {
        root.join("synth/pdk").join(&self.name)
    }

    /// The files that have to be on disk before OpenROAD can be started, and
    /// are not there in a fresh clone.
    pub fn files(&self, root: &Path) -> Vec<PathBuf> {
        let dir = self.dir(root);
        [&self.tech_lef, &self.cell_lef, &self.tracks, &self.rc].map(|f| dir.join(f)).into()
    }

    pub fn missing(&self, root: &Path) -> Vec<PathBuf> {
        self.files(root).into_iter().filter(|f| !f.is_file()).collect()
    }
}

/// Every process the repository knows about, by name.
pub fn platforms(root: &Path) -> Result<BTreeMap<String, Platform>> {
    let path = root.join("synth/platforms.toml");
    let mut table: BTreeMap<String, Platform> = fs::read_toml(&path)?;
    for (name, platform) in &mut table {
        platform.name = name.clone();
    }
    Ok(table)
}

/// The process the netlist is made of. Not a choice: `cold synth` mapped the
/// design to the cells of one particular library, and placing it means placing
/// those cells, so the platform follows the liberty rather than a flag.
pub fn platform_for(root: &Path, liberty: &Path) -> Result<Platform> {
    let name = liberty.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let table = platforms(root)?;
    let found = table.values().find(|p| p.liberty == name).cloned();
    let Some(platform) = found else {
        let known = table.values().map(|p| p.liberty.clone()).collect::<Vec<_>>().join(", ");
        return Err(Error::UnknownPlatform { library: name, known });
    };
    let missing = platform.missing(root);
    if !missing.is_empty() {
        return Err(Error::PlatformFiles {
            platform: platform.name.clone(),
            missing: missing.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\n"),
        });
    }
    Ok(platform)
}

/// What the floorplan was asked for. Kept in the result so a run with a
/// different clock or a tighter floorplan is a cache miss rather than a
/// silently reused answer.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Ask {
    /// The clock the design is constrained against, in MHz.
    pub clock_mhz: f64,
    pub utilization: f64,
    pub aspect_ratio: f64,
    pub core_space: f64,
    pub density: f64,
    pub io_delay_pct: f64,
    /// Whether every wire was actually routed, rather than only estimated by
    /// the global router.
    pub route: bool,
}

impl Ask {
    pub fn period_ns(&self) -> f64 {
        if self.clock_mhz > 0.0 { 1000.0 / self.clock_mhz } else { 0.0 }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlaceResult {
    pub core: String,
    pub variant: String,
    pub platform: String,
    pub library: String,
    pub ask: Ask,
    /// The whole die, in square microns: core plus the ring the pins sit in.
    pub die_um2: f64,
    pub core_um2: f64,
    /// What the placed cells occupy, fillers excluded -- comparable with the
    /// area `cold synth` reports, and bigger, because placement adds a clock
    /// tree and the buffers that repair what the wires broke.
    pub cell_um2: f64,
    /// Placed instances, fillers excluded.
    pub cells: u64,
    /// Worst and total negative slack, in nanoseconds, against `ask.clock_mhz`.
    pub wns_ns: f64,
    pub tns_ns: f64,
    pub power_w: Power,
    /// Where the layout is, for `cold place --gui` and for KLayout.
    pub db: PathBuf,
    pub def: PathBuf,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct Power {
    pub internal: f64,
    pub switching: f64,
    pub leakage: f64,
    pub total: f64,
}

impl PlaceResult {
    /// The frequency the layout supports: the period it was given, less the
    /// slack it had left over. One iteration of the loop a designer would run
    /// by hand, and honest as long as the target is in the right region --
    /// slack does not scale perfectly with the period, so a target that misses
    /// by a factor makes this optimistic.
    pub fn fmax_mhz(&self) -> f64 {
        let achieved = self.ask.period_ns() - self.wns_ns;
        if achieved > 0.0 { 1000.0 / achieved } else { 0.0 }
    }

    /// How much of the core the cells fill, as a fraction. What the floorplan
    /// asked for is `ask.utilization`; this is what it got, after the clock
    /// tree and the repair buffers.
    pub fn utilization(&self) -> f64 {
        if self.core_um2 > 0.0 { self.cell_um2 / self.core_um2 } else { 0.0 }
    }

    pub fn met_timing(&self) -> bool {
        self.wns_ns >= 0.0
    }
}

pub fn out_dir(root: &Path, core: &str, variant: &str) -> PathBuf {
    root.join("build/place").join(core).join(variant)
}

/// Place and route one variant, or return what the last run found if nothing
/// it depends on has changed.
#[allow(clippy::too_many_arguments)]
pub fn place(
    openroad: &str,
    root: &Path,
    core: &Core,
    variant: &Variant,
    synth: &synth::SynthResult,
    ask: Ask,
    force: bool,
    verbose: bool,
) -> Result<PlaceResult> {
    let dir = out_dir(root, &core.name, &variant.name);
    let json = dir.join("place.json");
    let netlist = crate::synth::netlist_path(root, &core.name, &variant.name);
    let Some(liberty) = crate::synth::liberty(root) else {
        return Err(Error::NoLiberty);
    };
    let platform = platform_for(root, &liberty)?;

    let inputs = platform.files(root).into_iter().chain([netlist.clone(), liberty.clone()]);
    if !force && !fs::stale(&json, inputs) {
        // The floorplan is not a file, so nothing about it is older or newer
        // than anything: a run that asked for a different clock is simply a
        // different question and gets asked again.
        match fs::read_json::<PlaceResult>(&json) {
            Ok(cached) if cached.ask == ask && cached.db.is_file() => return Ok(cached),
            _ => {}
        }
    }
    if !netlist.is_file() {
        return Err(Error::NoNetlist { core: core.name.clone(), variant: variant.name.clone() });
    }

    fs::create_dir(&dir)?;
    let sdc = dir.join("cold.sdc");
    fs::write(&sdc, &constraints(&platform, ask))?;
    let script = dir.join("place.tcl");
    fs::write(&script, &flow(root, &platform, &liberty, &netlist, &dir, ask, verbose))?;

    let mut command = Command::new(openroad);
    command.current_dir(root).arg("-exit").arg(&script);
    let out = cmd::output(&mut command, verbose)?;
    let log =
        format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    let log_path = dir.join("openroad.log");
    fs::write(&log_path, &log)?;
    if !out.status.success() {
        let (core, variant) = (core.name.clone(), variant.name.clone());
        return Err(Error::OpenRoad { core, variant, log: log_path });
    }

    let metrics = parse(&log)?;
    let result = PlaceResult {
        core: core.name.clone(),
        variant: variant.name.clone(),
        platform: platform.name.clone(),
        library: liberty.file_name().unwrap_or_default().to_string_lossy().into_owned(),
        ask,
        die_um2: metrics.get("die"),
        core_um2: metrics.get("core"),
        cell_um2: metrics.get("area"),
        cells: metrics.get("cells") as u64,
        wns_ns: metrics.get("wns"),
        tns_ns: metrics.get("tns"),
        power_w: metrics.power,
        db: dir.join("place.odb"),
        def: dir.join("place.def"),
    };
    // A synthesis that priced the design differently from the layout is not an
    // error -- placement adds cells on purpose -- but a layout smaller than the
    // netlist it came from means the two are not the same design.
    if result.cell_um2 > 0.0 && synth.area_um2.is_some_and(|a| result.cell_um2 < a * 0.9) {
        eprintln!(
            "cold: {}/{} placed {:.0} um2 of cells from a {:.0} um2 netlist; the layout may not be the design",
            core.name,
            variant.name,
            result.cell_um2,
            synth.area_um2.unwrap_or_default()
        );
    }
    fs::write_json(&json, &result)?;
    Ok(result)
}

/// Open a finished layout in OpenROAD's GUI. Nothing is measured here: it is
/// the answer to "let me look at the core", and it is a separate command
/// because it takes over the terminal until the window is closed.
pub fn gui(openroad: &str, result: &PlaceResult, verbose: bool) -> Result<()> {
    let script = result.db.with_file_name("gui.tcl");
    fs::write(&script, &format!("read_db {}\n", result.db.display()))?;
    let mut command = Command::new(openroad);
    command.arg("-gui").arg(&script);
    if verbose {
        eprintln!("+ {}", cmd::pretty(&command));
    }
    let status =
        command.status().map_err(|source| Error::Spawn { tool: openroad.to_string(), source })?;
    match status.success() {
        true => Ok(()),
        false => Err(Error::Failed { command: cmd::pretty(&command), output: String::new() }),
    }
}

// ---------------------------------------------------------------------------
// The constraints
// ---------------------------------------------------------------------------

/// The SDC every core in this repository gets, generated rather than written
/// because `cold_top`'s ports are the same in every one of them.
///
/// Three things are said. The clock, which is the whole question. The pins,
/// which are given a fifth of the period at each end so that the paths that
/// leave the design are constrained like paths that stay in it -- and a driving
/// cell, so an input's slew is a gate's rather than infinitely sharp. And the
/// two exceptions: reset is asynchronous and is not a timing path, and the
/// probe bus does not exist in silicon -- it is how the simulator watches the
/// core retire instructions, and timing it would be timing the test bench.
pub fn constraints(platform: &Platform, ask: Ask) -> String {
    let period = ask.period_ns();
    let io = period * ask.io_delay_pct / 100.0;
    let (cell, pin) =
        platform.driving_cell.split_once('/').unwrap_or((&platform.driving_cell, "Z"));
    format!(
        "# generated by cold place -- edit cores.toml or pass flags, not this file\n\
         create_clock -name clk -period {period:.4} [get_ports clk]\n\
         set clk_port [get_ports clk]\n\
         set data_inputs [lsearch -inline -all -not -exact [all_inputs] $clk_port]\n\
         set_input_delay -clock clk {io:.4} $data_inputs\n\
         set_output_delay -clock clk {io:.4} [all_outputs]\n\
         set_driving_cell -lib_cell {cell} -pin {pin} $data_inputs\n\
         set_false_path -from [get_ports rst_n]\n\
         set_false_path -to [get_ports probe_*]\n"
    )
}

// ---------------------------------------------------------------------------
// The flow
// ---------------------------------------------------------------------------

/// The Tcl OpenROAD runs, in the order a chip is made: read the design, decide
/// how big it is, place it, build the clock tree, route it, then say what it
/// turned out to be.
///
/// It is generated in full and left in build/place/<core>/<variant>/place.tcl,
/// so a step that goes wrong can be run again by hand, and so the flow is a
/// thing you can read rather than a thing the harness knows.
pub fn flow(
    root: &Path,
    p: &Platform,
    liberty: &Path,
    netlist: &Path,
    dir: &Path,
    ask: Ask,
    verbose: bool,
) -> String {
    let pdk = p.dir(root);
    let density = if ask.density > 0.0 { ask.density } else { p.place_density };
    let root_buf = p.clock_buffers.first().cloned().unwrap_or_default();
    let mut s = String::new();
    let mut line = |text: String| {
        s.push_str(&text);
        s.push('\n');
    };

    line("# generated by cold place; run it with `openroad -exit place.tcl`".into());
    line(format!("read_liberty {}", liberty.display()));
    line(format!("read_lef {}", pdk.join(&p.tech_lef).display()));
    line(format!("read_lef {}", pdk.join(&p.cell_lef).display()));
    line(format!("read_verilog {}", netlist.display()));
    line("link_design cold_top".into());
    line(format!("read_sdc {}", dir.join("cold.sdc").display()));
    // The layer resistance and capacitance of the process. Without it every
    // wire is free and the timing is a synthesis estimate again.
    line(format!("source {}", pdk.join(&p.rc).display()));
    if !p.dont_use.is_empty() {
        line(format!("set_dont_use {{{}}}", p.dont_use.join(" ")));
    }

    line("\n# floorplan".into());
    line(format!(
        "initialize_floorplan -site {} -utilization {} -aspect_ratio {} -core_space {}",
        p.site, ask.utilization, ask.aspect_ratio, ask.core_space
    ));
    line(format!("source {}", pdk.join(&p.tracks).display()));
    // yosys leaves constants as literal 1s and 0s; the library ties them.
    line(format!("insert_tiecells {} -prefix TIE_ONE_", p.tie_high));
    line(format!("insert_tiecells {} -prefix TIE_ZERO_", p.tie_low));
    line(format!(
        "place_pins -hor_layers {} -ver_layers {}",
        p.pin_layers.horizontal, p.pin_layers.vertical
    ));
    line(format!("tapcell -distance {} -tapcell_master {}", p.tap_distance, p.tap_cell));

    line("\n# placement".into());
    line(format!("global_placement -density {density}"));
    line("estimate_parasitics -placement".into());
    // Buffers the nets that placement made too long to drive; without it the
    // slack below is a report about wires nobody could have built.
    line("repair_design".into());
    line("detailed_placement".into());

    line("\n# clock tree".into());
    line(format!(
        "clock_tree_synthesis -buf_list {{{}}} -root_buf {} -sink_clustering_enable",
        p.clock_buffers.join(" "),
        root_buf
    ));
    line("set_propagated_clock [all_clocks]".into());
    line("estimate_parasitics -placement".into());
    line("detailed_placement".into());

    line("\n# routing".into());
    line(format!(
        "set_routing_layers -signal {min}-{max} -clock {clock}-{max}",
        min = p.route_layers.min,
        max = p.route_layers.max,
        clock = p.route_layers.clock
    ));
    line(format!(
        "global_route -congestion_iterations 30{}",
        if verbose { " -verbose" } else { "" }
    ));
    line("estimate_parasitics -global_routing".into());
    if ask.route {
        // The slow one, and the only one whose wires are real: detailed routing
        // puts every net on a track and reports what does not fit.
        line("detailed_route".into());
    }
    line(format!("filler_placement {{{}}}", p.fill_cells.join(" ")));

    line("\n# what it turned out to be".into());
    line(format!("write_db {}", dir.join("place.odb").display()));
    line(format!("write_def {}", dir.join("place.def").display()));
    line(METRICS.into());
    s
}

/// The Tcl that answers. Every number the harness reads is printed by this
/// block as `cold-metric <name> <value>`, so parsing never depends on the
/// wording of a tool's report -- the exception is power, which OpenSTA's own
/// command formats and which is read out of the table it prints.
const METRICS: &str = r#"proc cold_report {} {
  set block [ord::get_db_block]
  set dbu [expr {double([$block getDefUnits])}]
  set die [$block getDieArea]
  set core [$block getCoreArea]
  puts "cold-metric die [expr {[$die dx]*[$die dy]/($dbu*$dbu)}]"
  puts "cold-metric core [expr {[$core dx]*[$core dy]/($dbu*$dbu)}]"
  set cells 0
  set area 0
  foreach inst [$block getInsts] {
    set master [$inst getMaster]
    # fillers are the room between the design, not the design
    if {[$master getType] eq "CORE_SPACER"} { continue }
    incr cells
    set area [expr {$area + [$master getWidth]*[$master getHeight]}]
  }
  puts "cold-metric cells $cells"
  puts "cold-metric area [expr {$area/($dbu*$dbu)}]"
  puts "cold-metric wns [sta::worst_slack -max]"
  puts "cold-metric tns [sta::total_negative_slack -max]"
}
cold_report
report_power"#;

// ---------------------------------------------------------------------------
// Reading the answers
// ---------------------------------------------------------------------------

#[derive(Debug, Default)]
pub struct Metrics {
    pub values: BTreeMap<String, f64>,
    pub power: Power,
}

impl Metrics {
    pub fn get(&self, key: &str) -> f64 {
        self.values.get(key).copied().unwrap_or(0.0)
    }
}

/// The `cold-metric` lines, plus the `Total` row of `report_power`, which is
/// four watts figures and a percentage:
///
/// ```text
/// Total                  1.32e-02   9.34e-03   7.11e-04   2.33e-02 100.0%
/// ```
pub fn parse(log: &str) -> Result<Metrics> {
    let mut metrics = Metrics::default();
    for line in log.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        match fields.as_slice() {
            ["cold-metric", key, value] => {
                if let Ok(v) = value.parse::<f64>() {
                    metrics.values.insert((*key).to_string(), v);
                }
            }
            ["Total", internal, switching, leakage, total, ..] => {
                let parsed: Vec<f64> = [internal, switching, leakage, total]
                    .iter()
                    .filter_map(|f| f.parse::<f64>().ok())
                    .collect();
                if let [internal, switching, leakage, total] = parsed[..] {
                    metrics.power = Power { internal, switching, leakage, total };
                }
            }
            _ => {}
        }
    }
    // Slack with no timing arcs comes back as a number no clock could mean;
    // treating it as measured would put a fantasy in the frequency column.
    if metrics.get("wns").abs() > 1e6 {
        metrics.values.remove("wns");
    }
    if metrics.values.contains_key("die") { Ok(metrics) } else { Err(Error::NoLayout) }
}

// ---------------------------------------------------------------------------
// Tests
//
// The two halves that can be wrong without a tool noticing: the Tcl the harness
// generates -- checked against the platform description it came from -- and the
// reading of what OpenROAD printed, whose fixture is trimmed from a real run of
// frost/base on nangate45.
// ---------------------------------------------------------------------------
#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::Tree;

    fn platform() -> Platform {
        let mut table: BTreeMap<String, Platform> = toml::from_str(
            r#"
            [nangate45]
            liberty = "NangateOpenCellLibrary_typical.lib"
            tech_lef = "NangateOpenCellLibrary.tech.lef"
            cell_lef = "NangateOpenCellLibrary.macro.mod.lef"
            tracks = "make_tracks.tcl"
            rc = "setRC.tcl"
            site = "FreePDK45_38x28_10R_NP_162NW_34O"
            driving_cell = "BUF_X1/Z"
            tie_high = "LOGIC1_X1/Z"
            tie_low = "LOGIC0_X1/Z"
            tap_cell = "TAPCELL_X1"
            tap_distance = 120.0
            place_density = 0.30
            clock_buffers = ["BUF_X4"]
            fill_cells = ["FILLCELL_X1"]
            dont_use = ["AOI211_X1"]
            [nangate45.pin_layers]
            horizontal = "metal5"
            vertical = "metal6"
            [nangate45.route_layers]
            min = "metal2"
            max = "metal10"
            clock = "metal4"
            "#,
        )
        .unwrap();
        let mut p = table.remove("nangate45").unwrap();
        p.name = "nangate45".into();
        p
    }

    fn ask() -> Ask {
        Ask {
            clock_mhz: 400.0,
            utilization: 40.0,
            aspect_ratio: 1.0,
            core_space: 2.0,
            density: 0.0,
            io_delay_pct: 20.0,
            route: false,
        }
    }

    /// The real thing, trimmed: OpenROAD's own logging around the block the
    /// harness prints, and OpenSTA's power table under it.
    const LOG: &str = "\
[INFO DPL-0500] Runtime: 0.40s
cold-metric die 82817.3284
cold-metric core 80221.876
cold-metric cells 19515
cold-metric area 33969.53
cold-metric wns -2.099572131136439
cold-metric tns -785.4473205266144
Group                  Internal  Switching    Leakage      Total
                          Power      Power      Power      Power (Watts)
----------------------------------------------------------------
Sequential             8.29e-03   3.05e-03   2.68e-04   1.16e-02  49.8%
Combinational          4.92e-03   6.29e-03   4.43e-04   1.17e-02  50.2%
----------------------------------------------------------------
Total                  1.32e-02   9.34e-03   7.11e-04   2.33e-02 100.0%
";

    #[test]
    fn reads_the_layout_out_of_the_log() {
        let m = parse(LOG).unwrap();
        assert_eq!(m.get("die"), 82817.3284);
        assert_eq!(m.get("cells"), 19515.0);
        assert!((m.get("wns") + 2.0996).abs() < 1e-3);
        assert_eq!(m.power.total, 2.33e-02);
        assert_eq!(m.power.leakage, 7.11e-04);
    }

    /// A run that died before the report is a failure, not a chip of area zero.
    #[test]
    fn a_log_without_a_layout_is_an_error() {
        assert!(parse("[INFO ODB-0227] LEF file: ...\nError: no such file\n").is_err());
    }

    /// Slack is in nanoseconds and the period is too, so the frequency is the
    /// one arithmetic step between them -- 400 MHz asked for, 2.5 ns given,
    /// 2.1 ns of it missed, so a shade under 220 MHz.
    #[test]
    fn frequency_follows_the_slack() {
        let m = parse(LOG).unwrap();
        let r = PlaceResult {
            core: "frost".into(),
            variant: "base".into(),
            platform: "nangate45".into(),
            library: "NangateOpenCellLibrary_typical.lib".into(),
            ask: ask(),
            die_um2: m.get("die"),
            core_um2: m.get("core"),
            cell_um2: m.get("area"),
            cells: m.get("cells") as u64,
            wns_ns: m.get("wns"),
            tns_ns: m.get("tns"),
            power_w: m.power,
            db: PathBuf::new(),
            def: PathBuf::new(),
        };
        assert!(!r.met_timing());
        assert!((r.fmax_mhz() - 217.5).abs() < 1.0, "{}", r.fmax_mhz());
        assert!((r.utilization() - 0.423).abs() < 0.01);
    }

    #[test]
    fn constraints_name_the_ports_every_core_has() {
        let sdc = constraints(&platform(), ask());
        assert!(sdc.contains("create_clock -name clk -period 2.5000"));
        // a fifth of the period at each end
        assert!(sdc.contains("set_input_delay -clock clk 0.5000"));
        assert!(sdc.contains("set_driving_cell -lib_cell BUF_X1 -pin Z"));
        assert!(sdc.contains("set_false_path -from [get_ports rst_n]"));
        assert!(sdc.contains("set_false_path -to [get_ports probe_*]"));
    }

    #[test]
    fn the_flow_speaks_of_this_platform() {
        let tree = Tree::new();
        let p = platform();
        let tcl = flow(
            tree.path(),
            &p,
            Path::new("/lib/nangate.lib"),
            Path::new("/build/netlist.v"),
            Path::new("/build/place"),
            ask(),
            false,
        );
        assert!(tcl.contains("-site FreePDK45_38x28_10R_NP_162NW_34O"));
        assert!(tcl.contains("insert_tiecells LOGIC1_X1/Z"));
        assert!(tcl.contains("place_pins -hor_layers metal5 -ver_layers metal6"));
        assert!(tcl.contains("set_routing_layers -signal metal2-metal10 -clock metal4-metal10"));
        // density 0 in the ask means the density the process asks for
        assert!(tcl.contains("global_placement -density 0.3"));
        // and detailed routing is the thing you opt into
        assert!(!tcl.contains("\ndetailed_route"));
        let routed = flow(
            tree.path(),
            &p,
            Path::new("/lib/nangate.lib"),
            Path::new("/build/netlist.v"),
            Path::new("/build/place"),
            Ask { route: true, ..ask() },
            false,
        );
        assert!(routed.contains("\ndetailed_route"));
    }

    /// A platform is the files as much as the names: half a PDK is not one.
    #[test]
    fn a_platform_needs_its_files() {
        let tree = Tree::new();
        tree.write("synth/platforms.toml", PLATFORMS);
        let lib = tree.path().join("synth/lib/NangateOpenCellLibrary_typical.lib");
        let err = platform_for(tree.path(), &lib).unwrap_err().to_string();
        assert!(err.contains("NangateOpenCellLibrary.tech.lef"), "{err}");

        for f in ["NangateOpenCellLibrary.tech.lef", "x.macro.lef", "make_tracks.tcl", "setRC.tcl"]
        {
            tree.write(&format!("synth/pdk/nangate45/{f}"), "");
        }
        let p = platform_for(tree.path(), &lib).unwrap();
        assert_eq!(p.name, "nangate45");
        assert_eq!(p.site, "site");
    }

    /// A liberty nothing in platforms.toml describes is the other half of the
    /// same question, and the message says which libraries are described.
    #[test]
    fn a_library_without_a_platform_says_so() {
        let tree = Tree::new();
        tree.write("synth/platforms.toml", PLATFORMS);
        let err = platform_for(tree.path(), Path::new("/synth/lib/gf180.lib")).unwrap_err();
        let err = err.to_string();
        assert!(err.contains("gf180.lib"), "{err}");
        assert!(err.contains("NangateOpenCellLibrary_typical.lib"), "{err}");
    }

    const PLATFORMS: &str = r#"
        [nangate45]
        liberty = "NangateOpenCellLibrary_typical.lib"
        tech_lef = "NangateOpenCellLibrary.tech.lef"
        cell_lef = "x.macro.lef"
        tracks = "make_tracks.tcl"
        rc = "setRC.tcl"
        site = "site"
        driving_cell = "BUF_X1/Z"
        tie_high = "LOGIC1_X1/Z"
        tie_low = "LOGIC0_X1/Z"
        tap_cell = "TAPCELL_X1"
        tap_distance = 120.0
        place_density = 0.30
        clock_buffers = ["BUF_X4"]
        fill_cells = ["FILLCELL_X1"]
        dont_use = []
        [nangate45.pin_layers]
        horizontal = "metal5"
        vertical = "metal6"
        [nangate45.route_layers]
        min = "metal2"
        max = "metal10"
        clock = "metal4"
    "#;
}
