# Dhrystone on a cold core

The benchmark that gave the world DMIPS. It is 1984 vintage, it fits in cache,
it leans on `strcpy` and it has been optimised against for forty years -- and
that is exactly why it is here: a number everyone has, next to CoreMark, which
is the number everyone quotes today, next to `sw/bench`, which is ours and
measures one effect at a time. When a core makes all three move the same way,
the change is real.

The sources are riscv-tests' copy of `dhry_1.c`/`dhry_2.c`, used untouched from
`third_party/riscv-tests/benchmarks/dhrystone`, so `./sw/fetch-riscv-tests.sh`
is all the fetching this needs. What lives here is the platform underneath
them, and nothing else:

| file        | why it exists                                                            |
| ----------- | ------------------------------------------------------------------------ |
| `stdio.h`   | `dhrystone.h` includes it; there is no libc, so this declares `printf`    |
| `string.h`  | the same, for `strcpy`/`strcmp`, which libcold defines                    |
| `alloca.h`  | `dhrystone_main.c` includes it; the allocation is a compiler builtin      |
| `util.h`    | shadows riscv-tests' own, which speaks to a host through HTIF; ours       |
|             | marks the region of interest and checks the results                       |
| `dhry_portme.c` | `printf`, `debug_printf` and `setStats`                              |

## What the numbers mean

`dhrystone.h` picks `read_csr(mcycle)` as the clock on RISC-V and declares
`HZ` to be 1000000. Feed a cycle count into that and the two lines Dhrystone
prints read as:

- **Microseconds for one run** -- cycles per iteration. Nothing is scaled: at
  `HZ` ticks per second and one tick per cycle, a microsecond *is* a cycle.
- **Dhrystones per Second** -- iterations per second the core would reach at
  1 MHz. Divide by 1757 for DMIPS/MHz, which is the form everyone publishes.

`cold bench dhrystone` reports the same run as cycles in the region of
interest, which is the same measurement without the arithmetic. For a real
frequency, `cold synth` models one from the critical path; the two are kept
apart on purpose, because one is counted and the other is estimated.

One caveat that comes with the benchmark: a good third of Dhrystone is
`strcpy` and `strcmp`, so it measures libcold's versions of those as much as it
measures the core. They are in `sw/common/libcold.c`, byte at a time, the same
for every core -- which keeps the comparison between cores honest, and keeps
the absolute number lower than a vendor's.

## What is checked

Dhrystone has no checksum -- it is a benchmark from before that was standard
practice, and a core that computed nothing would still print a splendid score.
So `setStats(0)`, which the benchmark calls the instant the timed loop ends,
verifies the final values that Dhrystone's own report says the variables
"should be": `Int_Glob == 5`, `Bool_Glob == 1`, `Ch_1_Glob == 'A'`,
`Ch_2_Glob == 'B'`, `Arr_1_Glob[8] == 7`, and the four fields of `Ptr_Glob`.
A mismatch stops the program with a non-zero exit code, so `cold bench` calls
it a failure instead of a fast run.
