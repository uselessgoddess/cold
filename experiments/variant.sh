#!/usr/bin/env bash
# experiments/variant.sh NAME [-Gparam=value ...] -- build a simulator for one
# parameter set and run the whole test suite through it.
set -e
name=$1; shift
dir=build/var/$name
mkdir -p "$dir"
verilator --cc --exe --build -j 4 -O3 -Irtl -CFLAGS "-O2 -std=c++17 -Isim" \
    --top-module cold_top --Mdir "$dir" -o cold_sim "$@" \
    rtl/core/frost/*.sv sim/cold_tb.cpp > /dev/null
for t in hello alu branch hazard mem muldiv trap csr; do
  [ -f build/sw/$t.elf ] || continue
  if "$dir/cold_sim" build/sw/$t.elf --max-cycles 5000000 --mem-size 16777216 \
       --core frost --variant "$name" --json "$dir/$t.json" >/dev/null 2>"$dir/$t.log"; then
    printf '%-12s %-8s %s\n' "$name" "$t" "$(tail -1 "$dir/$t.log")"
  else
    printf '%-12s %-8s FAILED: %s\n' "$name" "$t" "$(tail -2 "$dir/$t.log" | tr '\n' ' ')"
  fi
done
