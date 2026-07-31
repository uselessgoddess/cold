// experiments/muldiv_tb.cpp -- standalone check of frost_muldiv against the
// spec, for every MUL_BITS/DIV_BITS setting.
//
//   experiments/muldiv.sh          builds and runs this for a list of widths
//
// The unit is driven exactly the way frost_core drives it: `start` is a level
// that stays high while the instruction sits in EX, and `flush` pulses when it
// leaves.
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <vector>

#include "Vfrost_muldiv.h"
#include "verilated.h"

enum { MUL = 0, MULH = 1, MULHSU = 2, MULHU = 3, DIV = 4, DIVU = 5, REM = 6, REMU = 7 };

static const char *kName[] = {"mul", "mulh", "mulhsu", "mulhu", "div", "divu", "rem", "remu"};

static uint32_t model(int op, uint32_t a, uint32_t b) {
  int64_t  sa = int32_t(a), sb = int32_t(b);
  uint64_t ua = a, ub = b;
  switch (op) {
    case MUL:    return uint32_t(uint64_t(sa * sb));
    case MULH:   return uint32_t(uint64_t(sa * sb) >> 32);
    case MULHSU: return uint32_t(uint64_t(int64_t(sa) * int64_t(ub)) >> 32);
    case MULHU:  return uint32_t((ua * ub) >> 32);
    case DIV:
      if (b == 0) return 0xFFFFFFFFu;
      if (a == 0x80000000u && b == 0xFFFFFFFFu) return 0x80000000u;
      return uint32_t(int32_t(sa / sb));
    case DIVU: return b == 0 ? 0xFFFFFFFFu : uint32_t(ua / ub);
    case REM:
      if (b == 0) return a;
      if (a == 0x80000000u && b == 0xFFFFFFFFu) return 0;
      return uint32_t(int32_t(sa % sb));
    case REMU: return b == 0 ? a : uint32_t(ua % ub);
  }
  return 0;
}

int main(int argc, char **argv) {
  Verilated::commandArgs(argc, argv);
  auto *dut = new Vfrost_muldiv;

  auto tick = [&]() {
    dut->clk = 0;
    dut->eval();
    dut->clk = 1;
    dut->eval();
  };

  dut->rst_n = 0;
  dut->start = 0;
  dut->flush = 0;
  for (int i = 0; i < 4; i++) tick();
  dut->rst_n = 1;

  // one operation, driven the way the core drives it
  auto run = [&](int op, uint32_t a, uint32_t b, int *cycles) -> uint32_t {
    dut->op    = op;
    dut->a     = a;
    dut->b     = b;
    dut->start = 1;
    dut->flush = 0;
    int n = 0;
    for (; n < 200; n++) {
      dut->clk = 0;
      dut->eval();
      if (dut->done) break;
      tick();
    }
    uint32_t r = dut->result;
    // the instruction leaves EX: start drops and flush pulses
    dut->flush = 1;
    tick();
    dut->flush = 0;
    dut->start = 0;
    tick();
    if (cycles) *cycles = n;
    return r;
  };

  std::vector<uint32_t> vals = {0,          1,          2,          3,
                                7,          0x7fffffff, 0x80000000, 0xffffffff,
                                0x40000000, 0x0000ffff, 0xffff0000, 0x12345678,
                                0xdeadbeef, 6,          10,         100};
  for (int i = 0; i < 64; i++) vals.push_back(uint32_t(std::rand()) ^ (uint32_t(std::rand()) << 16));

  int fails = 0, total = 0;
  int worst[8] = {0};
  for (int op = 0; op < 8; op++) {
    for (uint32_t a : vals) {
      for (uint32_t b : vals) {
        int      cyc = 0;
        uint32_t got = run(op, a, b, &cyc);
        uint32_t want = model(op, a, b);
        if (cyc > worst[op]) worst[op] = cyc;
        total++;
        if (got != want && fails < 20) {
          std::printf("FAIL %-6s a=%08x b=%08x got=%08x want=%08x\n", kName[op], a, b, got, want);
          fails++;
        } else if (got != want) {
          fails++;
        }
      }
    }
  }

  // and one back-to-back burst, which is where a stale done flag shows up
  for (int i = 0; i < 200; i++) {
    int      op   = i % 8;
    uint32_t a    = uint32_t(std::rand()) * 2654435761u + uint32_t(i);
    uint32_t b    = uint32_t(std::rand()) + uint32_t(i) * 7u;
    uint32_t got  = run(op, a, b, nullptr);
    uint32_t want = model(op, a, b);
    total++;
    if (got != want) {
      if (fails < 20)
        std::printf("FAIL burst %-6s a=%08x b=%08x got=%08x want=%08x\n", kName[op], a, b, got, want);
      fails++;
    }
  }

  std::printf("%s: %d checks, %d failures  (cycles:", argv[0], total, fails);
  for (int op = 0; op < 8; op++) std::printf(" %s=%d", kName[op], worst[op]);
  std::printf(")\n");

  dut->final();
  delete dut;
  return fails ? 1 : 0;
}
