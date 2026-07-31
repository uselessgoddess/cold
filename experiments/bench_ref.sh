#!/usr/bin/env bash
# experiments/bench_ref.sh -- compile every coldbench kernel for this machine
# and print the checksum it produces here.
#
# The point is independence: the constant a benchmark checks itself against was
# produced by a different compiler for a different architecture, so agreement
# means the simulated core computed the right answer rather than the answer the
# simulated core happens to compute. Run this after changing a kernel, then
# paste the new number into the bench_result() call. CI runs it too.
set -e
cd "$(dirname "$0")/.."
out=build/bench_ref
mkdir -p "$out"
rc=0
for src in sw/bench/*.c; do
  name=$(basename "$src" .c)
  ${CC:-cc} -O2 -std=c11 -Wall -DCOLD_HOST -Isw/bench -o "$out/$name" "$src"
  "$out/$name" || rc=1
done
exit $rc
