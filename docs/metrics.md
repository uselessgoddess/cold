# Metrics

Every number the harness prints, where it came from, and how much of your
weekend you should bet on it.

A harness whose job is comparison has exactly one unforgivable failure: making
a wrong number look like a right one. So every table ends with the same
footnote, and it is the most important line the tool prints:

```
counted: cycles, instret, ipc.  synthesised: area, depth.  modelled: mhz, time, energy (see cores.toml).
```

Three tiers, in decreasing order of how much they are worth:

| tier | means | numbers |
| --- | --- | --- |
| **counted** | the design really did this, exactly | cycles, instret, IPC, every probe counter |
| **synthesised** | a real tool really mapped the RTL | cells, flops, area, logic depth |
| **modelled** | arithmetic on the two above, with coefficients in `cores.toml` | frequency, time, energy |

The modelled numbers are not measurements and no free toolchain can make them
into measurements: yosys has no timing engine and no power engine. What they
*are* is monotone functions of things that were measured, applied identically
to every variant. **Trust the ratios, not the absolutes.**

## The counted numbers

### cycles

Clock edges between reset deassertion and the store to the `EXIT` register, or
between `cold_roi_begin()` and `cold_roi_end()` if the program marked a region
of interest. The simulator counts them; there is nothing to model.

Cycles depend on the memory model, which is why the bench table quotes the
latencies the run actually used rather than the ones you asked for. The default
is `imem_latency = 1`, `dmem_latency = 1` -- a perfect cache. Raise them
(`--imem-latency 4`) when you want to know whether your idea survives a real
memory system; an idea that only wins with a perfect cache is worth knowing
about before you build it.

### instret

Retired instructions, counted from `probe_retire_valid`. It is the honesty
check on every experiment: **two variants running the same binary must retire
the same number of instructions.** If they do not, either the software changed
or the core is executing something different, and the comparison is void. The
`--events` table puts `instret` next to `cycles` for exactly this reason.

### ipc

`instret / cycles`. When the harness sums a suite it recomputes IPC from the
totals rather than averaging the per-program figures, because the average of
two ratios is not the ratio of the two sums and only one of those is true.

### the probe counters

18 events, listed in [`rtl/cold_defs.svh`](../rtl/cold_defs.svh) and
[`sim/cold_events.h`](../sim/cold_events.h), printed by `--events`. Five are
cycle counters ("cycles lost to X"), the rest are occurrence counters ("X
happened"):

| cycles lost to | |
| --- | --- |
| `stall_fetch` | decode was starved by the fetch unit |
| `stall_hazard` | decode was blocked by a data hazard |
| `stall_mem` | the memory stage waited for the bus |
| `stall_muldiv` | execute waited for the mul/div unit |
| `flush` | the front end was squashed by a redirect |

| what happened | |
| --- | --- |
| `branch`, `branch_taken`, `branch_miss` | retired conditional branches, of which taken, of which mispredicted |
| `jump`, `jump_ind` | retired `jal`, retired `jalr` |
| `load`, `store` | retired memory instructions |
| `mul`, `div`, `csr` | retired multiplies, divides, CSR accesses |
| `trap` | taken traps |
| `imem_req`, `dmem_req` | accepted bus requests |

The cycle counters are sampled independently every cycle, so **they overlap**:
one cycle can be lost to a fetch stall and a hazard at once, and the sum can
exceed the cycle count. `./cold run --events` prints the sum with that warning
attached rather than pretending the categories partition the run.

`--events` is how you answer "did I bend the system, and where". A change that
moves cycles without moving any counter usually means the counter you needed
does not exist yet -- see
[adding-a-core.md](adding-a-core.md#adding-a-probe-counter).

### sim khz

How fast the *simulation* ran, on your machine, in simulated kilohertz. It is a
property of your laptop and Verilator, not of the design, and it is in the
table only so you know whether to go and make coffee. Never report it as a
result. Note the irony it exposes, though: a bigger core simulates slower and
may well run faster, which is the entire reason `est time` exists.

## The synthesised numbers

`cold synth` runs yosys for real. `cells` and `flops` are counts of what came
out of `abc`, and they are measurements of the RTL as written.

### area (ge)

Cells priced by the gate-equivalent table in `cores.toml` (NAND2 = 1). Always
present, because the energy model and every ratio in `cold compare` are stated
in gate equivalents and must not change units depending on what happens to be
installed on your machine.

### area (um2)

Only when a liberty file is in `synth/lib/` (see
[`synth/fetch-liberty.sh`](../synth/fetch-liberty.sh)). Then the column is the
library's own cell areas, in square microns, for a real process. This is the
most trustworthy area number available here -- and it is still pre-place and
route, so it does not know about wires.

### depth

The longest topological path through the mapped netlist (`ltp -noff`, flops
excluded), in gate levels. This is a *measurement* of the netlist and a *proxy*
for the critical path: static timing analysis would rule out some of the paths
`ltp` happily counts, so depth is pessimistic. It is pessimistic in the same
way for every variant, which is what makes the ratio between two rows
meaningful even where the absolute figure is not.

## The modelled numbers

### est mhz and est time (modelled)

```
est mhz  = 1000 / (depth * ns_per_level)          ns_per_level = 0.030 in cores.toml
est time = cycles * 1000 / est mhz                (nanoseconds)
```

Thirty picoseconds per gate level puts `frost`'s 91-level base configuration at
366 MHz and its 65-level slow-multiply configuration at 513 MHz, which is the
right neighbourhood for a simple in-order core on an open 45 nm library. If
your process is faster or slower, change one number in `cores.toml` and every
frequency moves with it -- the ratios do not.

**`est time` is the column that settles arguments.** A variant with fewer
cycles is not automatically faster, because it may have bought those cycles
with a longer critical path:

```
core/variant       cycles  vs base    ipc  est mhz  est time  vs base
frost/base      1 728 641        -  0.792      366  4.719 ms        =
frost/nomuldiv  5 033 579   0.343x  0.811      513  9.815 ms   0.481x
```

`nomuldiv` clocks 40% higher and is less than half the speed. That is why
`compare` prints two `vs base` columns: the one next to `cycles` is what the
simulation counted, the one next to `est time` is what the silicon would do.
When they disagree, the second one is the answer.

Every ratio is written the way a person reads it: `1.24x` means 1.24 times
better than the baseline, `0.80x` means 20% worse, and `=` means the same.

### energy (modelled)

```
energy = cycles  * area_kge      * pj_per_kge_cycle     clock tree + leakage
       + instret * pj_per_instret                       decode, regfile, writeback
       + imem_req    * pj_per_imem_req
       + dmem_req    * pj_per_dmem_req
       + mul         * pj_per_mul
       + stall_muldiv* pj_per_div                       per iteration cycle, not per divide
       + flush       * pj_per_flush
```

with the picojoule coefficients in `cores.toml`, order-of-magnitude figures for
a 45 nm process. The first term is the point of the model: **the clock tree and
the leakage bill run whether or not the core retires anything**, so a stall
costs energy twice over, and an experiment that trades area for cycles moves
both terms in opposite directions. That trade is exactly what the number exists
to expose.

What the model does not know: signal activity within a cycle, memory array
energy beyond a flat per-access figure, voltage or frequency scaling, and
anything about wires.

## How `compare` aggregates

`cold compare` reports **geometric means** over the benchmarks the selected
variants have in common, so that a benchmark running for a million cycles does
not outvote one running for a thousand. It prints which benchmarks those were.
Variants with different ISAs (`nomuldiv` is `rv32i`) share fewer programs, and
the intersection is what gets compared -- never a mixture.

Area and frequency are properties of the design rather than of a run, so they
are taken as they are, not averaged.

## Reading a comparison honestly

1. Check `instret` first. Same binary, same count, or the rest is noise.
2. Read `est time`, not `cycles`.
3. Look at `area (ge)` before celebrating: everything is faster if you may
   spend unlimited gates.
4. Use `--events` to explain the change. A win you cannot attribute to a
   counter is a win you cannot defend.
5. Re-run with a slower memory (`--imem-latency 4 --dmem-latency 4`) if the
   idea touches the front end.
6. Remember which tier each column is in. The footnote is printed under every
   table because it is easy to forget by the third one.
