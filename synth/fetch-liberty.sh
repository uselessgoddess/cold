#!/usr/bin/env bash
# synth/fetch-liberty.sh -- put a real standard cell library in synth/lib.
#
# Optional. Without one, `cold synth` maps to a generic gate set and reports
# area in NAND2 equivalents, which is enough to compare two variants of the
# same core and not enough to say what a chip would cost. With one, yosys maps
# to real cells and reports the library's own area units (square microns for
# every library below), and `cold bench` reports the same relative numbers on
# a firmer footing.
#
#   ./synth/fetch-liberty.sh              # the default library (nangate45)
#   ./synth/fetch-liberty.sh sky130       # or name one
#   ./synth/fetch-liberty.sh --list
#
# Whatever lands in synth/lib/*.lib is picked up automatically, so a library
# you obtained some other way works just as well -- drop it in that directory.
set -e
cd "$(dirname "$0")/.."

# Both come from OpenROAD-flow-scripts, which ships each library as a single
# uncompressed .lib -- that is the shape yosys wants and the shape `cold synth`
# looks for. ASAP7 is deliberately absent: its liberty is gzipped and split
# across five files by cell family, so it needs more than a download to be
# usable, and one 7nm number would not be comparable to the others anyway.
nangate45_url=https://raw.githubusercontent.com/The-OpenROAD-Project/OpenROAD-flow-scripts/master/flow/platforms/nangate45/lib/NangateOpenCellLibrary_typical.lib
nangate45_desc="Nangate 45nm open cell library, typical corner (~15 MB)"

sky130_url=https://raw.githubusercontent.com/The-OpenROAD-Project/OpenROAD-flow-scripts/master/flow/platforms/sky130hd/lib/sky130_fd_sc_hd__tt_025C_1v80.lib
sky130_desc="SkyWater 130nm high density, typical 25C 1.8V (~13 MB)"

usage() {
  echo "libraries:"
  echo "  nangate45   $nangate45_desc"
  echo "  sky130      $sky130_desc"
}

name=${1:-nangate45}
case "$name" in
  --list|-l|list) usage; exit 0 ;;
  nangate45|sky130) ;;
  *) echo "unknown library: $name"; usage; exit 1 ;;
esac

url_var=${name}_url
url=${!url_var}
mkdir -p synth/lib
out=synth/lib/$(basename "$url")

if [ -s "$out" ]; then
  echo "already here: $out"
else
  echo "fetching $name"
  # -f so a 404 is an error rather than a 400-byte "not found" page that yosys
  # would then fail to parse with a much less helpful message
  curl -fL --progress-bar -o "$out.part" "$url"
  mv "$out.part" "$out"
  echo "wrote $out"
fi

# One library at a time: `cold synth` takes the first .lib it finds, and two
# libraries in that directory would make the choice depend on sort order.
count=$(find synth/lib -name '*.lib' | wc -l)
if [ "$count" -gt 1 ]; then
  echo
  echo "note: synth/lib has $count libraries and cold synth uses the first by name:"
  find synth/lib -name '*.lib' | sort | sed 's/^/  /'
fi

echo
echo "run \`cold synth -V all --force\` to redo the numbers against it."
