#!/usr/bin/env bash
# sw/fetch-coremark.sh -- EEMBC's CoreMark, the benchmark everyone quotes.
#
# Optional. coldbench (sw/bench) is ours and is built to isolate one effect per
# kernel; CoreMark is the one number people outside this repository recognise,
# and it is a workload nobody here tuned for. `cold bench` runs it as another
# benchmark once this has been run.
#
#   ./sw/fetch-coremark.sh
#
# The port lives in sw/coremark and the benchmark sources are used exactly as
# published -- CoreMark's run rules forbid touching them, and a benchmark you
# edited is a benchmark you cannot compare with anyone else's.
#
# Note what this does *not* give you: a CoreMark score. That is iterations per
# second, and seconds on a simulated core come from `cold synth`'s modelled
# frequency, not from a stopwatch. What you get is cycles per iteration, which
# is the part of the score the design actually decides.
set -e
cd "$(dirname "$0")/.."

repo=https://github.com/eembc/coremark
# v1.01 plus the fixes that followed it; pinned so that "the score moved" can
# only mean the core moved.
rev=1f483d5b8316753a742cbf5590caf5bd0a4e4777

dir=third_party/coremark
if [ -e "$dir/core_main.c" ]; then
  have=$(git -C "$dir" rev-parse HEAD)
  if [ "$have" = "$rev" ]; then
    echo "already here: $dir at $rev"
    exit 0
  fi
  echo "note: $dir is at $have, not the pinned $rev"
  echo "delete it and run this again to move to the pinned revision."
  exit 0
fi

mkdir -p third_party
if [ ! -d "$dir/.git" ]; then
  git clone --quiet "$repo" "$dir"
fi
git -C "$dir" checkout --quiet "$rev"

echo "wrote $dir at $rev"
echo
echo "run \`cold bench coremark\` -- or \`cold bench\` for the whole suite."
