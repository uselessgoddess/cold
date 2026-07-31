#!/usr/bin/env bash
# experiments/muldiv.sh -- run the standalone mul/div checker over every width.
set -e
cd "$(dirname "$0")/.."
rc=0
for cfg in "32 1" "32 4" "8 1" "4 2" "2 8" "1 1" "1 32"; do
  set -- $cfg
  m=$1; d=$2
  dir=build/exp/muldiv_${m}_${d}
  mkdir -p "$dir"
  verilator --cc --exe --build -j 4 -Irtl --top-module frost_muldiv \
      -GMUL_BITS=$m -GDIV_BITS=$d --Mdir "$dir" -o md_tb \
      -CFLAGS "-O2 -std=c++17" rtl/core/frost/frost_muldiv.sv experiments/muldiv_tb.cpp > /dev/null
  printf 'MUL_BITS=%-3s DIV_BITS=%-3s ' "$m" "$d"
  "$dir/md_tb" | sed "s|$dir/md_tb: ||" || rc=1
done
exit $rc
