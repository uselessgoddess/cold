# cold

A harness for experimenting with CPU core ideas, and a ridiculous RISC-V core
to try them on.

The premise: an idea about a processor is cheap, and finding out whether it was
a good idea is expensive. This repository makes the second part one command.
Change the RTL, run `./cold compare`, and read one table that says how many
cycles it took, how many gates it cost, how fast it could run and how much
energy it burned -- with the parts that were counted, the parts that were
synthesised and the parts that were modelled labelled as such, because a
comparison you cannot trust is worse than no comparison.

```
$ ./cold compare base nomuldiv slowmd
comparing 3 on 28 benchmarks: crc32, divmod, matmul, nqueens, qsort, sha256, ...
(geometric means; every ratio is against frost/base)

core/variant       cycles  vs base    ipc  est mhz  est time  vs base  area (ge)      energy  vs base
--------------  ---------  -------  -----  -------  --------  -------  ---------  ----------  -------
frost/base      1 728 641        -  0.792      366  4.719 ms        =     39 966   74.251 uJ        =
--------------  ---------  -------  -----  -------  --------  -------  ---------  ----------  -------
frost/nomuldiv  5 033 579   0.343x  0.811      513  9.815 ms   0.481x     26 934  172.403 uJ   0.431x
frost/slowmd    2 794 819   0.619x  0.490      513  5.450 ms   0.866x     32 158   92.637 uJ   0.802x
```

Read that table as the argument for why the harness exists. `nomuldiv` is the
smallest design and the highest clocked -- it drops the multiplier, so its
critical path is shorter and it runs 40% faster -- and it is still less than
half the speed of the baseline, because it needs three times the cycles. A
cycle count alone would have told you the opposite of the truth.

## Quick start

```sh
sudo apt-get install clang-18 lld-18 verilator yosys   # or brew, or nix
git clone https://github.com/uselessgoddess/cold && cd cold

./cold doctor          # is this machine able to produce a trustworthy number
./cold test            # does the core still obey the ISA
./cold bench           # what does it cost
./cold compare base bimodal --events
```

Everything is built on demand, so there is no configure step and no makefile to
learn; `./cold` builds the harness itself the first time you run it. Only clang,
lld and verilator are required. yosys is needed for the area, frequency and
energy columns, and without it those columns print `-` rather than a guess.
OpenROAD is needed only by `./cold place`, which turns the design into a
floorplan and measures it -- see [docs/physical.md](docs/physical.md).

Three optional fetches make the suites real, and each is a pinned git clone:

```sh
./sw/fetch-riscv-tests.sh   # the official ISA tests, and Dhrystone
./sw/fetch-coremark.sh      # CoreMark
./sw/fetch-embench.sh       # Embench IoT: eighteen more workloads
./synth/fetch-platform.sh nangate45   # a cell library and its geometry: real area, and a layout
```

## What you get

| command | what it answers |
| --- | --- |
| `./cold doctor` | is the toolchain real, and do the RTL and the simulator still agree |
| `./cold list` | which cores and variants exist |
| `./cold test` | does it still obey the ISA -- sw/tests plus riscv-tests |
| `./cold bench` | cycles, IPC, modelled time and energy per benchmark |
| `./cold synth` | gates, flops, logic depth, modelled frequency |
| `./cold place` | the same design as a chip: die area, measured slack, power, and a layout to look at |
| `./cold compare a b c` | all of the above, every variant side by side |
| `./cold run prog.elf` | one program, with `--vcd` for a waveform and `--commit-log` for a trace |
| `./cold dis prog.elf` | the disassembly, without hunting for the right objdump |

Add `--events` to `run`, `bench` or `compare` and the probe counters come with
it -- where the cycles went, and what retired (columns trimmed to fit):

```
core/variant       cycles     instret  stall_fetch  stall_hazard      flush  branch_miss
-------------  ----------  ----------  -----------  ------------  ---------  -----------
frost/base     76 365 735  60 885 555    8 592 522     3 195 075  2 720 781    2 720 781
frost/nopred   79 160 722  60 885 555    9 080 966     3 195 075  4 402 284    4 402 284
frost/bimodal  73 016 249  60 885 555    5 864 614     3 195 075  1 628 314    1 628 314
frost/bht256   72 583 960  60 885 555    5 589 532     3 195 075  1 468 559    1 468 559
```

Four variants, the same 60 885 555 instructions retired by each -- the software
did not change, so every difference is the hardware -- and the whole story in
the mispredict column.

## The core

`frost` is a five-stage in-order RV32IM_Zicsr: fetch, decode, execute, memory,
writeback, with a bypass network, a bimodal-capable branch predictor and a
configurable multiplier and divider. It passes the official riscv-tests, boots
CoreMark, Dhrystone and Embench, and is deliberately ordinary. It is the thing
your idea has to beat.

Ten variants ship with it, and every one of them is a parameter override rather
than a fork of the RTL -- `./cold list` prints them. That restriction is what
makes `./cold compare` honest: two rows of the table always came from the same
sources.

## Experimenting

The point of the harness is that the interesting experiments are cheap to try:

- **Change the internal logic, not the ISA.** A new instruction means new
  software, and new software cannot be compared against old numbers. Every
  variant above runs bit-identical binaries.
- **Add a parameter** to `cold_top`, three lines to `cores.toml`, and you have
  a variant that `compare` will put in the table.
- **Add a core.** A directory of SystemVerilog presenting `module cold_top`
  with the port list in `rtl/core/frost/top.sv` is a core; nothing in the
  harness knows anything else about `frost`. See
  [docs/adding-a-core.md](docs/adding-a-core.md).
- **Add a probe counter** when your idea has a number worth watching -- one
  line in `rtl/cold_defs.svh` and one in `sim/cold_events.h`, and `--events`
  prints it. `./cold doctor` fails if the two ever drift apart.

## Documentation

- [docs/architecture.md](docs/architecture.md) -- what the pieces are and how a
  run flows through them
- [docs/metrics.md](docs/metrics.md) -- every number the harness prints, how it
  was obtained, and how much to trust it
- [docs/physical.md](docs/physical.md) -- `cold place`: what the design costs
  once it is a floorplan, and how to look at it
- [docs/adding-a-core.md](docs/adding-a-core.md) -- adding a variant, a core, a
  benchmark or a counter

## Layout

```
rtl/          the cores. rtl/cold_defs.svh is shared; rtl/core/frost is one core
sim/          the C++ testbench: memory, MMIO device, probe counters, JSON report
sw/           bare-metal software: runtime, ISA tests, benchmarks, fetch scripts
synth/        the yosys flow's inputs, the platforms `cold place` knows, and the
              scripts that fetch a process
harness/      the `cold` command, in Rust: a library, and a CLI over it
docs/         the documents above
experiments/  scripts kept from investigations, reusable as examples
build/        everything generated, and nothing else: `rm -rf build` is a clean
```
