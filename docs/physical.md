# Physical synthesis

`cold synth` maps the RTL to gates and prices them out of a standard cell
library. That is a real number and an incomplete one: a chip is the cells, plus
the room between them, plus a clock tree that did not exist in the netlist, plus
wires whose delay is most of the critical path at 45nm. `cold place` builds the
thing and measures it.

```
$ ./cold place --core frost --variants base

core/variant  die (um2)  cells (um2)   cells  util  target mhz  wns (ns)  fmax mhz  power (mW)
------------  ---------  -----------  ------  ----  ----------  --------  --------  ----------
frost/base       82 817       34 091  19 600   42%         366    -2.199       203        23.8
```

Read it against `cold synth`, which said 39 966 gate equivalents and 366 MHz for
the same variant. The area was roughly right; the frequency was not. 366 MHz was
logic depth times a constant, and it does not know about wires, the clock tree,
or the buffers `repair_design` had to add to drive nets that turned out to be
long. 203 MHz is what OpenSTA says about a layout. Both numbers stay in the
repository, because the cheap one is what you iterate against and the expensive
one is what you believe.

![the die](screenshots/frost-base-die.png)

19 600 cells on a 288 x 288 micron die. Zoomed in far enough that cells are
cells again -- the rows, the power rails, and the gaps global placement left for
the router:

![twenty microns of it](screenshots/frost-base-zoom.png)

## Getting the tools

Two things are needed and neither is in a distribution's package list.

```sh
./synth/fetch-platform.sh nangate45     # or sky130hd; --list shows both
```

That fetches the standard cell library into `synth/lib/` -- the same file
`cold synth` uses, so the two commands agree about what a cell costs -- and the
LEF, track and layer-RC files into `synth/pdk/<platform>/`. Everything comes
from [OpenROAD-flow-scripts](https://github.com/The-OpenROAD-Project/OpenROAD-flow-scripts),
pinned to a revision in the script.

Then OpenROAD itself. If it is on your PATH, nothing else is required. If it is
not -- and on most machines it is not -- there is a wrapper that runs the
official image with this repository mounted:

```sh
COLD_OPENROAD=synth/openroad-docker.sh ./cold place
```

`./cold doctor` says which of these are present, and what is missing without
them.

## What happens

The flow is generated in full and left in
`build/place/<core>/<variant>/place.tcl`, so it is a script you can read, edit
and run by hand. In order:

| step | what it does |
| --- | --- |
| `read_liberty`, `read_lef`, `read_verilog` | the netlist `cold synth` wrote, and the process it was mapped to |
| `read_sdc` | the constraints, generated next to it as `cold.sdc` |
| `initialize_floorplan` | a square core big enough for the cells at the asked-for utilization |
| `insert_tiecells` | yosys leaves constants as literal 1s and 0s; the library ties them |
| `place_pins`, `tapcell` | the ports on the die edge, and the well taps the process requires |
| `global_placement` | every cell gets a position |
| `repair_design` | buffers the nets placement made too long to drive |
| `detailed_placement` | and legalises what that moved |
| `clock_tree_synthesis` | the clock becomes a tree of buffers, which is where a good part of the power goes |
| `global_route` | every net gets a path, and the parasitics become real |
| `detailed_route` | only with `--route`: every net gets a track, and you find out whether it fits |
| `filler_placement` | the rows are filled so the layout is manufacturable |

Then the numbers, measured on the database rather than parsed out of a report:
the die and core rectangles, the cells and their area with fillers excluded,
worst and total negative slack from OpenSTA, and power.

The result is cached in `build/place/<core>/<variant>/place.json` and reused
until the netlist, the platform files or the question change -- a different
clock is a different question, so `--clock 500` runs again.

## The constraints

`cold_top` has the same ports in every core, so the SDC is generated rather than
written:

```tcl
create_clock -name clk -period 2.7322 [get_ports clk]
set clk_port [get_ports clk]
set data_inputs [lsearch -inline -all -not -exact [all_inputs] $clk_port]
set_input_delay -clock clk 0.5464 $data_inputs
set_output_delay -clock clk 0.5464 [all_outputs]
set_driving_cell -lib_cell BUF_X1 -pin Z $data_inputs
set_false_path -from [get_ports rst_n]
set_false_path -to [get_ports probe_*]
```

The clock is the whole question: with no flag it is what `cold synth` predicted,
which keeps the target in the region where trading slack for a period means
something. The inputs and outputs are given a fifth of the period at each end
and a driving cell, so the paths through the pins are constrained like paths in
a chip rather than left free. And two things are excluded on purpose: reset is
asynchronous, and the probe bus is how the simulator watches the core retire
instructions -- it does not exist in silicon, and timing it would be timing the
test bench.

## Looking at it

```sh
COLD_OPENROAD=synth/openroad-docker.sh ./cold place --gui
```

opens the layout in OpenROAD's GUI: the placement, the clock tree, the routing,
the timing report, and a heat map of where the congestion is. The wrapper
forwards `$DISPLAY`, so this works from a normal desktop session. The DEF next
to it opens in KLayout, and the pictures above were rendered without a screen at
all -- `experiments/save-image.tcl` shows how.

## What to believe

| number | how it was obtained |
| --- | --- |
| die, core area | measured on the floorplan |
| cell area, cells | measured on the layout, fillers excluded, clock tree and repair buffers included |
| wns, tns | OpenSTA over placement and global-route parasitics |
| fmax | the target clock less that slack -- one iteration, not a search, so it is optimistic if the target was far out |
| power | OpenSTA at a default switching activity, which is the one number here that does not know what the design is running |

Utilization is the other thing to keep in view. The die is a choice --
`--utilization` decides how much air the design gets -- so comparing dies across
variants only means something at the same setting, while the cell area means the
same thing regardless. That is why both are in the table.

## Configuration

`cores.toml`'s `[place]` section holds the choices: utilization, aspect ratio,
core space, placement density and the IO delay fraction. Every one can be
overridden for a run with a flag.

`synth/platforms.toml` holds the things a process fixes rather than chooses: the
site name, the tie cells, the tap cell and its spacing, the clock buffers, the
filler cells, the pin and routing layers, and the cells not to use. Adding a
platform is a table there and an entry in `synth/fetch-platform.sh`; nothing in
the harness knows the name of a process.
