# Prototype of the flow cold place generates, written by hand to find out what
# OpenROAD actually answers before any of it is generated from Rust.
set root /tmp/gh-issue-solver-1786992603394
set pdk $root/synth/pdk/nangate45
set out $root/build/place/frost/base
file mkdir $out

read_liberty $root/synth/lib/NangateOpenCellLibrary_typical.lib
read_lef $pdk/NangateOpenCellLibrary.tech.lef
read_lef $pdk/NangateOpenCellLibrary.macro.mod.lef
read_verilog $root/build/synth/frost/base/netlist.v
link_design cold_top
read_sdc $out/cold.sdc

set_dont_use {TAPCELL_X1 FILLCELL_X1 AOI211_X1 OAI211_X1}

initialize_floorplan -site FreePDK45_38x28_10R_NP_162NW_34O -utilization 40 -aspect_ratio 1.0 -core_space 2.0
source $pdk/make_tracks.tcl
source $pdk/setRC.tcl
insert_tiecells LOGIC1_X1/Z -prefix TIE_ONE_
insert_tiecells LOGIC0_X1/Z -prefix TIE_ZERO_
place_pins -hor_layers metal5 -ver_layers metal6
tapcell -distance 120 -tapcell_master TAPCELL_X1

global_placement -density 0.60
estimate_parasitics -placement
repair_design
detailed_placement

clock_tree_synthesis -buf_list BUF_X4 -root_buf BUF_X4 -sink_clustering_enable
set_propagated_clock [all_clocks]
estimate_parasitics -placement
detailed_placement

set_routing_layers -signal metal2-metal10 -clock metal4-metal10
global_route -congestion_iterations 30
estimate_parasitics -global_routing
filler_placement {FILLCELL_X32 FILLCELL_X16 FILLCELL_X8 FILLCELL_X4 FILLCELL_X2 FILLCELL_X1}

puts "cold-metric wns [sta::worst_slack -max]"
puts "cold-metric tns [sta::total_negative_slack -max]"
set block [ord::get_db_block]
set dbu [$block getDefUnits]
set die [$block getDieArea]
puts "cold-metric die [expr {[$die dx]*[$die dy]/double($dbu*$dbu)}]"
set core [$block getCoreArea]
puts "cold-metric core [expr {[$core dx]*[$core dy]/double($dbu*$dbu)}]"
set cells 0
set area 0
foreach inst [$block getInsts] {
  set m [$inst getMaster]
  if {[$m getType] eq "CORE_SPACER"} continue
  incr cells
  set area [expr {$area + [$m getWidth]*[$m getHeight]}]
}
puts "cold-metric cells $cells"
puts "cold-metric area [expr {$area/double($dbu*$dbu)}]"
report_power
write_def $out/place.def
write_db $out/place.odb
