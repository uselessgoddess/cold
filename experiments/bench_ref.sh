#!/bin/sh
# bench_ref.sh -- the reference checksums, from the host.
#
# Every benchmark in sw/bench is a pure function of a fixed seed, so the same
# source compiled for x86 must produce the same checksum a simulated cold core
# does. This builds the host side of that comparison: run it after writing a
# kernel to learn the number `bench_result` should be told to expect, and run it
# again when a benchmark changes to find out whether the change was intended.
#
#   experiments/bench_ref.sh            every benchmark
#   experiments/bench_ref.sh sieve      just one
#
# A line saying MISMATCH means the reference in the source is stale; a `cold
# bench` that says the same thing means the core is wrong. That is the whole
# point of having two.
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
out=$root/build/bench-ref
cc=${CC:-cc}
mkdir -p "$out"

status=0
for src in "$root"/sw/bench/*.c; do
    name=$(basename "$src" .c)
    # An argument selects benchmarks by name; no arguments means all of them.
    if [ $# -gt 0 ]; then
        case " $* " in *" $name "*) ;; *) continue ;; esac
    fi
    "$cc" -O2 -DCOLD_HOST -I"$root/sw/bench" -o "$out/$name" "$src"
    "$out/$name" || status=1
done
exit $status
