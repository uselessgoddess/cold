# Architecture

What the pieces are, what each one is allowed to know about the others, and
how a run flows through them.

The shape of the whole thing is one sentence: **the harness knows about
`cold_top` and nothing else about your design.** Everything below is a
consequence of taking that seriously.

```
cores.toml ─── the only file that knows which designs exist
    │
    ├──> rtl/core/<name>/*.sv ──> verilator ──> build/sim/<core>/<variant>/  ─┐
    │            │                  (+ sim/cold_tb.cpp, sim/memory.h)         │
    │            └──> yosys ──────> build/synth/<core>/<variant>.json ───┐    │
    │                                                                    │    │
    └── sw/ ──> clang ──> build/sw/<isa>/<suite>/<prog>.elf ─────────────────┘
                                                                         │    │
                                                    area, depth ─────────┘    │
                                                    cycles, events, exit code ┘
                                                                         │
                                                    harness/ ── one table ┘
```

## The contract

A **core** is a directory of SystemVerilog that presents `module cold_top`
with the port list in [`rtl/core/frost/frost_top.sv`](../rtl/core/frost/frost_top.sv):

- `clk`, `rst_n`;
- an instruction port and a data port, both valid/ready request plus valid
  response, with no fixed latency -- the testbench is free to answer late, and
  `--imem-latency` / `--dmem-latency` make it do so;
- a retire probe (`probe_retire_valid`, `_pc`, `_insn`) and `probe_events`, a
  32-bit mask sampled every cycle.

A **variant** is that same core with different parameters, and nothing else.
No generated files, no `ifdef`s, no second copy of the RTL: the harness passes
overrides to Verilator as `-GNAME=VALUE` and to yosys as `chparam`. `cold
doctor` checks that every core still declares `cold_top` and that every
parameter named in `cores.toml` actually exists, so a typo is an error rather
than a silently ignored override.

That restriction is the whole reason `cold compare` is worth reading: two rows
of its table always came from the same sources, and differ only in the thing
you said they differ in.

The RTL is written in the portable subset of SystemVerilog -- no packages, no
enums, no structs in ports -- because Yosys and Verilator have to read the same
files without a shim.

## The simulator

[`sim/cold_tb.cpp`](../sim/cold_tb.cpp) is the testbench, and it is
core-agnostic: it instantiates `Vcold_top`, which is whatever Verilator built.
It provides

- **memory** ([`sim/memory.h`](../sim/memory.h)) -- a flat array at `mem_base`,
  loaded directly from the ELF's program headers, with a configurable latency
  and a request queue on each port;
- **a device** at `0x1000_0000` -- `PUTC` at +0x00, `EXIT` at +0x04, `ROI` at
  +0x08 and a readable cycle counter at +0x0C
  ([`sw/common/mmio.h`](../sw/common/mmio.h));
- **the counters** -- every set bit of `probe_events` is added into a 64-bit
  counter every cycle, and `probe_retire_valid` drives `instret` and the commit
  log.

The verdict of a run is the program's own exit code, written to the `EXIT`
register. Nothing in the harness inspects registers or memory to decide whether
a test passed; the program does that itself and says so.

`ROI` brackets the region a benchmark wants measured: `cold_roi_begin()` and
`cold_roi_end()` ([`sw/common/cold.h`](../sw/common/cold.h)) let a benchmark
exclude its own setup and its printing from the numbers being compared. The
JSON report carries both `total` and `roi`, and the harness reports the ROI
when there is one.

The simulator writes a JSON report -- core, variant, program, status, exit
code, and the counters. That file is the only thing the harness reads back, so
a simulator that died before writing one leaves a gap in the table rather than
a stale row (the harness checks that the report names the run it asked for).

One simulator binary is built per (core, variant, trace) triple under
`build/sim/`. Verilating `frost` takes a couple of seconds; a sweep over ten
variants pays that once and then runs at a few megahertz.

## The software

Everything under `sw/` is bare metal: `crt0.S` sets up a stack and a trap
vector, `libcold.c` provides printing and checking, and `link.ld` places the
program at `mem_base`. There is no libc and no compiler runtime -- clang is
invoked with `-nostdlibinc` and never links `libgcc` or `compiler-rt`, so
`rv32i` builds call the soft multiply and divide in `libcold.c`.

The important rule: **software is built per ISA, never per variant.**
`build/sw/rv32im/` and `build/sw/rv32i/` are the only two trees. A `MULDIV=0`
core and a `MULDIV=1` core differ in what the hardware offers, so they get
different binaries; two variants with the same ISA share the exact same ELF
files. Comparing two designs on two different binaries would not be comparing
the designs.

The suites:

| directory | what it is |
| --- | --- |
| `sw/tests` | our own directed tests: alu, branch, hazard, mem, muldiv, csr, trap |
| `third_party/riscv-tests` | the official ISA conformance suite, fetched |
| `sw/bench` | eight small benchmarks written for this repository |
| `sw/coremark`, `sw/dhrystone`, `sw/embench` | glue for the fetched suites |

A program is a single source file, or a directory of sources named after the
program. That is all `cold` needs in order to find it.

## Synthesis

`cold synth` runs yosys with `hierarchy -check -top cold_top`, `synth -top
cold_top -flatten`, `abc -g <gate set>`, `opt_clean`, `stat` and `ltp -noff`,
with the variant's parameters as `chparam`. Cell counts and flop counts are
measurements. The critical path is not -- see
[metrics.md](metrics.md#est-mhz-and-est-time-modelled).

The numbers come out of the log yosys writes, and yosys changed how it writes
`stat` in 0.36: the count moved from the right of the cell name to the left, and
gained an area column. Both layouts are read, because the yosys a distribution
ships is often the older one.

A liberty file in `synth/lib/` (see [`synth/fetch-liberty.sh`](../synth/fetch-liberty.sh))
adds an area in square microns from the library's own cell areas. Depth always
comes from the generic gate mapping, liberty or not, so two machines with
different libraries disagree about area and agree about frequency.

## The harness

`harness/` is a Rust crate: a library that answers questions about the
repository, and a binary named `cold` that asks them and prints the answers.
`./cold` at the repository root builds it on demand and forwards to it, so
there is nothing to install.

Nothing in the library prints, and nothing in it uses `anyhow`: it returns data
or a `cold::Error`, which is what lets the tests read the answers instead of
scraping them out of a table. The command line is the other side of that line
-- it is where a message a person reads is composed, and the only place errors
are flattened into one.

| module | responsibility |
| --- | --- |
| `config.rs` | `cores.toml`: designs, variants, and the two models |
| `toolchain.rs` | finding clang, lld, verilator, yosys -- by compiling something with each |
| `sw.rs` | discovering and building the programs |
| `sim.rs` | verilating a variant, running a program, reading the JSON back |
| `synth.rs` | the yosys flow and its log parser |
| `report.rs` | counters plus synthesis, through the models, into aligned tables |
| `doctor.rs` | the invariants: the event table, the `cold_top` contract |
| `error.rs`, `fs.rs`, `cmd.rs` | the one error type, and the file and process calls that carry their path or command into it |
| `cli/` | what was typed (`args.rs`), the commands (`harness.rs`, `compare.rs`, `events.rs`) |
| `main.rs` | parse, dispatch, exit status. Fifteen lines |

## How a run flows

`./cold bench -V base,bimodal`, end to end:

1. **toolchain** -- probe clang, lld, verilator, yosys. Each probe compiles or
   elaborates something, because a clang that answers `--version` and cannot
   emit RISC-V is not a toolchain.
2. **select** -- resolve the core and the variants from `cores.toml`.
3. **software** -- build every benchmark once per required ISA, into
   `build/sw/<isa>/bench/`.
4. **simulators** -- verilate each variant that is out of date. Staleness is
   any RTL source, the testbench, `rtl/cold_defs.svh` or `cores.toml` being
   newer than the binary; parameters live in `cores.toml`, so that last one is
   not optional.
5. **synthesis** -- run yosys per variant, cached in `build/synth/`, unless
   `--no-synth`.
6. **run** -- every (program, variant) pair, up to `-j` at a time, each writing
   its JSON to `build/report/`.
7. **report** -- apply the models, print the table, print the footnote that
   says which columns were counted, which were synthesised and which were
   modelled.

Steps 3 to 6 are all cached by timestamp; `-f` forces them. `rm -rf build` is
the clean, and nothing generated is ever written anywhere else.

## The probe event table, written twice

The 18 events are declared in [`rtl/cold_defs.svh`](../rtl/cold_defs.svh) as
`COLD_EV_*` bit indices, and again in [`sim/cold_events.h`](../sim/cold_events.h)
with a name, a help string and whether it counts cycles or occurrences. Two
declarations of the same thing is a bug waiting to happen -- if they drift, the
harness keeps running and quietly attributes cycles to the wrong event, which
is precisely the failure a measurement tool must not have.

So `cold doctor` parses both files and refuses to run if the index, the name or
the count disagree. Adding a counter means editing both, and the check tells
you when you edited one.
