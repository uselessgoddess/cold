# Renders a placed layout to PNGs without a screen -- how the pictures in the
# pull request and docs/physical.md were made. Outside the GUI, save_image has
# no window to take a view from, so the area is passed to it.
#
#   docker run --rm -v $PWD:$PWD -w $PWD -e QT_QPA_PLATFORM=offscreen \\
#     openroad/orfs openroad -exit experiments/save-image.tcl
read_db /tmp/gh-issue-solver-1786992603394/build/place/frost/base/place.odb
set shots /tmp/gh-issue-solver-1786992603394/docs/screenshots
set block [ord::get_db_block]
set dbu [expr {double([$block getDefUnits])}]
set die [$block getDieArea]
set x0 [expr {[$die xMin]/$dbu}]
set y0 [expr {[$die yMin]/$dbu}]
set x1 [expr {[$die xMax]/$dbu}]
set y1 [expr {[$die yMax]/$dbu}]

# The whole die: 19 600 cells at 45nm, so what it shows is the shape of the
# floorplan and how evenly placement filled it, not any individual gate.
gui::save_image $shots/frost-base-die.png $x0 $y0 $x1 $y1 900

# Twenty microns of it, where the cells are cells again: the rows, the gaps
# global placement left for the router, and the clock buffers among them.
set cx [expr {($x0+$x1)/2}]
set cy [expr {($y0+$y1)/2}]
gui::save_image $shots/frost-base-zoom.png [expr {$cx-10}] [expr {$cy-10}] \
  [expr {$cx+10}] [expr {$cy+10}] 900
