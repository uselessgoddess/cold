# Adding things

A variant, a core, a benchmark, a test, a counter. In that order, because that
is the order of increasing effort, and most experiments never get past the
first one.

## Adding a variant

Three lines in [`cores.toml`](../cores.toml):

```toml
  [[core.variant]]
  name        = "bht1k"
  desc        = "a thousand-entry branch history table"
  params      = { BRANCH_PRED = 2, BHT_BITS = 10 }
```

`params` are passed to Verilator as `-G` and to yosys as `chparam`, so the
parameter has to exist on `cold_top`; `cold doctor` says so if it does not,
rather than letting you find out three minutes into a sweep. Add `isa =
"rv32i"` when the variant removes something the compiler may otherwise emit --
that is how `nomuldiv` gets a software multiply.

Then:

```sh
./cold test -V bht1k          # still obeys the ISA?
./cold compare base bht1k     # was it worth it?
```

If your idea can be expressed as a parameter, express it as a parameter. A
variant is guaranteed to be comparable with every other variant of the same
core, because they are the same RTL.

## Adding a parameter

When the idea does not fit an existing knob, add one to `cold_top` and thread
it down. Two rules:

- **the default must reproduce today's behaviour**, so that `base` numbers do
  not move and old comparisons stay valid;
- **it must be synthesisable as a constant**, since yosys sees it too. A
  generate block around two implementations is fine; a parameter that only the
  testbench understands is not.

```systemverilog
module cold_top #(
    ...
    parameter int BHT_BITS = 6,
    parameter int MY_IDEA  = 0   // 0 = what the core did before
) (
```

Rebuild is automatic: any RTL source, `rtl/cold_defs.svh` or `cores.toml` being
newer than a simulator re-verilates it.

## Adding a core

A core is a directory of SystemVerilog presenting `module cold_top` with the
port list in [`rtl/core/frost/frost_top.sv`](../rtl/core/frost/frost_top.sv).
Nothing in the harness knows anything else about `frost` -- not its pipeline
depth, not its module names, not its ISA beyond what `cores.toml` says.

1. `mkdir rtl/core/mycore` and write the RTL. Every `.sv` file in the directory
   is a source, sorted by name; `.svh` files are includes and are not compiled
   on their own. The shared constants are in `rtl/cold_defs.svh`.
2. Present the contract exactly:

   ```systemverilog
   module cold_top #(
       parameter logic [31:0] BOOT_ADDR = 32'h8000_0000
       // whatever else you want to sweep
   ) (
       input  logic clk, rst_n,
       // imem: valid/ready request, valid response, no fixed latency
       // dmem: the same, plus we/be/wdata
       // probes: retire valid/pc/insn, and a 32-bit event mask
   );
   ```

   Copy the port list verbatim from `frost_top.sv`; the testbench binds by
   name. Drive `probe_events` with the bits in `rtl/cold_defs.svh` that apply
   to you, and leave the rest at zero -- an event a design cannot have simply
   reads as zero, and `--events` hides columns that never fire.

3. Add a `[[core]]` block:

   ```toml
   [[core]]
   name        = "mycore"
   desc        = "what makes it interesting"
   dir         = "rtl/core/mycore"

     [[core.variant]]
     name    = "base"
     default = true
   ```

4. `./cold doctor` (contract and parameters), then `./cold test -c mycore`
   (the ISA), then `./cold bench -c mycore`.

If a conformance test is one your design deliberately does not pass, say so
instead of deleting it:

```toml
  [core.cannot]
  "rv32ui-p-ma_data" = "traps on misaligned access, which the spec permits"
```

`cold test` prints the name and the reason instead of running it, so the
omission stays visible in every run rather than disappearing.

The wrapper is also where a core grows sideways. A cache, a bus arbiter, a
coprocessor, or a hundred and twenty-eight cores behind one memory port all
live inside `cold_top`, and the harness does not notice.

## Adding a benchmark

Drop a `.c` file in `sw/bench/`. A program is a single source file, or a
directory of sources named after the program -- there is no list to update.

The shape, from [`sw/bench/bench.h`](../sw/bench/bench.h):

```c
#include "bench.h"

static uint8_t data[4096];

int main(void) {
  bench_fill(data, sizeof data, 0x12345678u);   // setup, outside the ROI

  cold_roi_begin();
  uint32_t got = my_kernel(data, sizeof data);  // the only thing measured
  cold_roi_end();

  return bench_result("mybench", got, 0xdeadbeefu);  // checked, not printed
}
```

Two things are not optional:

- **the region of interest.** Everything outside `cold_roi_begin()` /
  `cold_roi_end()` -- building inputs, printing -- is reported separately, so
  the compared numbers are the kernel and nothing else.
- **the checksum.** `bench_result` compares against a reference and stops the
  program with a non-zero exit code on a mismatch. A benchmark whose output
  nobody checks measures nothing: a core that drops every other store would
  post an excellent time. `experiments/bench_ref.sh` compiles the same source
  for the host with `-DCOLD_HOST` and prints the reference values.

Keep it deterministic and keep it short. `bench_rand` is an xorshift so that
building the input never shows up in the profile of the kernel it feeds.

## Adding a test

`sw/tests/` holds directed tests, in assembly for anything about the ISA and in
C for anything else. The verdict is the exit code and nothing else: the harness
never inspects registers or memory to decide whether a test passed.

```asm
#include "check.h"
    TEST(1)
    li   a0, 5
    addi a0, a0, 6
    CHECK_EQ(a0, 11)
```

`s11` holds the number of the check being run, so a failure reports both a
message and an exit code saying exactly which one it was. A `.S` test that
mentions `mul`, `div` or `rem` is automatically marked as needing the M
extension and is skipped on `rv32i` variants.

For real ISA coverage, `./sw/fetch-riscv-tests.sh` clones the official suite;
it then runs like anything else, since the harness understands the `tohost`
protocol its environment uses.

## Adding a probe counter

When an idea has a number worth watching, the harness should count it rather
than you inferring it from cycles.

1. [`rtl/cold_defs.svh`](../rtl/cold_defs.svh) -- a bit index. Keep the cycle
   counters ("cycles lost to X") in the low block and the occurrence counters
   after them, and bump `COLD_EV_COUNT`:

   ```systemverilog
   localparam int COLD_EV_MY_EVENT = 18; // retired frobnications
   localparam int COLD_EV_COUNT    = 19;
   ```

2. [`sim/cold_events.h`](../sim/cold_events.h) -- the same event, in the same
   position, with a help string and whether it counts cycles:

   ```c
   {"my_event",  "retired frobnications",  false},
   ```

3. Drive `probe_events[COLD_EV_MY_EVENT]` in the RTL. The testbench samples the
   whole mask every cycle and adds every set bit into a 64-bit counter, so a
   cycle counter is "the condition held this cycle" and an occurrence counter
   is "it happened this cycle" -- there is no separate pulse protocol.

4. `./cold doctor`. It parses both files and fails if the index, the name or
   the count disagree, because a drifted table would keep running and quietly
   attribute cycles to the wrong event.

Then `--events` prints it everywhere, including as a column in
`./cold compare --events`, and the help string is what the per-run table shows
next to it.

## Adding an energy or frequency coefficient

The models live in `cores.toml` and are deliberately simple: frequency is
`depth * ns_per_level`, energy is a linear combination of counted events plus a
per-cycle term proportional to synthesised area. If your experiment makes one
of those terms wrong -- a design whose multiplier burns far more than
`pj_per_mul` -- change the coefficient and say so in the pull request, because
every number in every table moves with it.

Do not add a coefficient the harness cannot count. Every term in the energy
model multiplies either a probe counter or synthesised area, and that is what
keeps it from becoming a wish.

## Before you push

```sh
cargo fmt --manifest-path harness/Cargo.toml
cargo clippy --manifest-path harness/Cargo.toml --all-targets -- -D warnings
cargo test  --manifest-path harness/Cargo.toml
./cold doctor && ./cold test && ./cold bench
```

CI runs exactly this. `./cold doctor` is the one that catches the mistake you
did not know you made.
