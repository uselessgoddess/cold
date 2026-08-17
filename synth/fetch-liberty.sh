#!/usr/bin/env bash
set -e
cd "$(dirname "$0")/.."

nangate45_url=https://raw.githubusercontent.com/The-OpenROAD-Project/OpenROAD-flow-scripts/master/flow/platforms/nangate45/lib/NangateOpenCellLibrary_typical.lib
nangate45_desc="Nangate 45nm open cell library"

sky130_url=https://raw.githubusercontent.com/The-OpenROAD-Project/OpenROAD-flow-scripts/master/flow/platforms/sky130hd/lib/sky130_fd_sc_hd__tt_025C_1v80.lib
sky130_desc="SkyWater 130nm high density"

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
  curl -fL --progress-bar -o "$out.part" "$url"
  mv "$out.part" "$out"
  echo "wrote $out"
fi

count=$(find synth/lib -name '*.lib' | wc -l)
if [ "$count" -gt 1 ]; then
  echo
  echo "note: synth/lib has $count libraries and cold synth uses the first by name:"
  find synth/lib -name '*.lib' | sort | sed 's/^/  /'
fi

echo
echo "run \`cold synth -V all --force\` to redo the numbers against it."
