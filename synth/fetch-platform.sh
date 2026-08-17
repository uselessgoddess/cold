#!/usr/bin/env bash
# The process files the flows read: a liberty for `cold synth`, and the geometry
# `cold place` needs on top of it. Everything comes from the platform directories
# of OpenROAD-flow-scripts, which is where the same files come from for OpenROAD
# itself, so the numbers are comparable with anybody else's.
set -e
cd "$(dirname "$0")/.."

# Pinned, like every other fetch script here: a platform that changes under a
# repository is a set of numbers nobody can reproduce.
rev=${COLD_ORFS_REV:-02608ee8e3f1b49741bf2b3931a68bdddd631c2a}
base=https://raw.githubusercontent.com/The-OpenROAD-Project/OpenROAD-flow-scripts/$rev/flow/platforms

nangate45_desc="Nangate 45nm open cell library (FreePDK45)"
nangate45_files="lib/NangateOpenCellLibrary_typical.lib
lef/NangateOpenCellLibrary.tech.lef
lef/NangateOpenCellLibrary.macro.mod.lef
make_tracks.tcl
setRC.tcl"

sky130hd_desc="SkyWater 130nm high density -- the one that reaches real silicon"
sky130hd_files="lib/sky130_fd_sc_hd__tt_025C_1v80.lib
lef/sky130_fd_sc_hd.tlef
lef/sky130_fd_sc_hd_merged.lef
make_tracks.tcl
setRC.tcl"

usage() {
  echo "usage: synth/fetch-platform.sh [nangate45|sky130hd]"
  echo
  echo "platforms:"
  echo "  nangate45   $nangate45_desc"
  echo "  sky130hd    $sky130hd_desc"
}

name=${1:-nangate45}
case "$name" in
  --list|-l|list) usage; exit 0 ;;
  --help|-h) usage; exit 0 ;;
  nangate45|sky130hd) ;;
  *) echo "unknown platform: $name"; echo; usage; exit 1 ;;
esac

files_var=${name}_files
mkdir -p synth/lib "synth/pdk/$name"

fetched=0
for rel in ${!files_var}; do
  # The liberty goes where `cold synth` already looks; the geometry is only
  # `cold place`'s business and stays out of its way.
  case "$rel" in
    lib/*) out=synth/lib/$(basename "$rel") ;;
    *)     out=synth/pdk/$name/$(basename "$rel") ;;
  esac
  if [ -s "$out" ]; then
    echo "already here: $out"
    continue
  fi
  echo "fetching $rel"
  curl -fL --progress-bar -o "$out.part" "$base/$name/$rel"
  mv "$out.part" "$out"
  fetched=$((fetched + 1))
done
[ "$fetched" -gt 0 ] && echo "wrote $fetched file(s) for $name"

count=$(find synth/lib -name '*.lib' | wc -l)
if [ "$count" -gt 1 ]; then
  echo
  echo "note: synth/lib has $count libraries and cold synth uses the first by name:"
  find synth/lib -name '*.lib' | sort | sed 's/^/  /'
fi

echo
echo "run \`cold synth -V all --force\` for area in square microns,"
echo "and \`cold place\` to place and route it for real."
