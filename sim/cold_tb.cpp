// cold_tb.cpp -- the core-agnostic Verilator testbench.
//
// It knows nothing about any particular core: it drives `cold_top`, models the
// two buses with a configurable latency, implements the tiny MMIO device the
// software uses to print and to exit, and writes the cycle-accurate metrics out
// as JSON.
//
// Usage: cold_sim <program.elf> [options]   (see --help)
#include <cinttypes>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <chrono>
#include <deque>
#include <string>
#include <vector>

#include "Vcold_top.h"
#include "verilated.h"
#ifdef COLD_TRACE
#include "verilated_vcd_c.h"
#endif

#include "cold_events.h"
#include "memory.h"

using cold::kEventCount;
using cold::kEvents;
using cold::kMmioBase;
using cold::kMmioSize;
using cold::Memory;

namespace {

struct Options {
  std::string elf;
  std::string json_path;
  std::string commit_log;
  std::string vcd_path;
  uint32_t    mem_base      = 0x8000'0000u;
  uint64_t    mem_size      = 256u * 1024 * 1024;
  uint64_t    max_cycles    = 100'000'000ull;
  int         imem_latency  = 1;
  int         dmem_latency  = 1;
  bool        quiet         = false;
  std::string core_name     = "unknown";
  std::string variant_name  = "unknown";
};

struct Counters {
  uint64_t cycles  = 0;
  uint64_t instret = 0;
  uint64_t events[kEventCount] = {0};

  Counters operator-(const Counters &o) const {
    Counters r;
    r.cycles  = cycles - o.cycles;
    r.instret = instret - o.instret;
    for (int i = 0; i < kEventCount; i++) r.events[i] = events[i] - o.events[i];
    return r;
  }
};

struct BusResponse {
  uint64_t ready_cycle;
  uint32_t data;
};

void usage() {
  std::fprintf(stderr,
      "usage: cold_sim <program.elf> [options]\n"
      "  --max-cycles N       stop after N cycles (default 100000000)\n"
      "  --imem-latency N     instruction bus latency in cycles (>=1)\n"
      "  --dmem-latency N     data bus latency in cycles (>=1)\n"
      "  --mem-base ADDR      base of the memory window (default 0x80000000)\n"
      "  --mem-size BYTES     size of the memory window (default 256M)\n"
      "  --json PATH          write the metrics as JSON\n"
      "  --commit-log PATH    write one line per retired instruction\n"
      "  --vcd PATH           write a VCD trace (needs a --trace build)\n"
      "  --core NAME          name recorded in the JSON output\n"
      "  --variant NAME       variant recorded in the JSON output\n"
      "  --quiet              do not print the human-readable summary\n");
}

uint64_t parse_u64(const char *s) { return std::strtoull(s, nullptr, 0); }

void write_counters_json(std::FILE *f, const char *key, const Counters &c,
                         double seconds) {
  std::fprintf(f, "  \"%s\": {\n", key);
  std::fprintf(f, "    \"cycles\": %" PRIu64 ",\n", c.cycles);
  std::fprintf(f, "    \"instret\": %" PRIu64 ",\n", c.instret);
  std::fprintf(f, "    \"ipc\": %.6f,\n",
               c.cycles ? double(c.instret) / double(c.cycles) : 0.0);
  if (seconds >= 0.0) {
    std::fprintf(f, "    \"host_seconds\": %.6f,\n", seconds);
    std::fprintf(f, "    \"host_khz\": %.1f,\n",
                 seconds > 0 ? double(c.cycles) / seconds / 1e3 : 0.0);
  }
  std::fprintf(f, "    \"events\": {\n");
  for (int i = 0; i < kEventCount; i++) {
    std::fprintf(f, "      \"%s\": %" PRIu64 "%s\n", kEvents[i].name, c.events[i],
                 i + 1 == kEventCount ? "" : ",");
  }
  std::fprintf(f, "    }\n");
  std::fprintf(f, "  }%s\n", std::strcmp(key, "roi") == 0 ? "" : ",");
}

}  // namespace

int main(int argc, char **argv) {
  Options opt;
  std::vector<char *> vargs;
  vargs.push_back(argv[0]);

  for (int i = 1; i < argc; i++) {
    std::string a = argv[i];
    auto next = [&]() -> const char * {
      if (i + 1 >= argc) {
        std::fprintf(stderr, "cold_sim: %s needs an argument\n", a.c_str());
        std::exit(3);
      }
      return argv[++i];
    };
    if (a == "-h" || a == "--help") { usage(); return 0; }
    else if (a == "--max-cycles")   opt.max_cycles   = parse_u64(next());
    else if (a == "--imem-latency") opt.imem_latency = int(parse_u64(next()));
    else if (a == "--dmem-latency") opt.dmem_latency = int(parse_u64(next()));
    else if (a == "--mem-base")     opt.mem_base     = uint32_t(parse_u64(next()));
    else if (a == "--mem-size")     opt.mem_size     = parse_u64(next());
    else if (a == "--json")         opt.json_path    = next();
    else if (a == "--commit-log")   opt.commit_log   = next();
    else if (a == "--vcd")          opt.vcd_path     = next();
    else if (a == "--core")         opt.core_name    = next();
    else if (a == "--variant")      opt.variant_name = next();
    else if (a == "--quiet")        opt.quiet        = true;
    else if (a.rfind("-", 0) == 0)  vargs.push_back(argv[i]);
    else if (opt.elf.empty())       opt.elf          = a;
    else { std::fprintf(stderr, "cold_sim: unexpected argument %s\n", a.c_str()); return 3; }
  }

  if (opt.elf.empty()) { usage(); return 3; }
  if (opt.imem_latency < 1 || opt.dmem_latency < 1) {
    std::fprintf(stderr, "cold_sim: bus latency must be at least 1 cycle\n");
    return 3;
  }

  Verilated::commandArgs(int(vargs.size()), vargs.data());

  Memory mem(opt.mem_base, opt.mem_size);
  cold::ElfImage img;
  try {
    img = cold::load_elf(opt.elf, mem);
  } catch (const std::exception &e) {
    std::fprintf(stderr, "cold_sim: %s\n", e.what());
    return 3;
  }

  uint32_t tohost = 0;
  if (auto it = img.symbols.find("tohost"); it != img.symbols.end()) tohost = it->second;

  auto *top = new Vcold_top;

#ifdef COLD_TRACE
  VerilatedVcdC *vcd = nullptr;
  if (!opt.vcd_path.empty()) {
    Verilated::traceEverOn(true);
    vcd = new VerilatedVcdC;
    top->trace(vcd, 99);
    vcd->open(opt.vcd_path.c_str());
  }
#else
  if (!opt.vcd_path.empty()) {
    std::fprintf(stderr,
                 "cold_sim: this binary was built without tracing, rebuild "
                 "with `cold build --trace`\n");
    return 3;
  }
#endif

  std::FILE *clog = nullptr;
  if (!opt.commit_log.empty()) {
    clog = std::fopen(opt.commit_log.c_str(), "w");
    if (!clog) { std::fprintf(stderr, "cold_sim: cannot write %s\n", opt.commit_log.c_str()); return 3; }
  }

  std::deque<BusResponse> imem_q, dmem_q;
  Counters                total, roi_start, roi;
  bool                    roi_active = false, roi_seen = false;
  bool                    finished = false, timeout = false, fault = false;
  int                     exit_code = 0;
  uint64_t                cycle = 0;

  // ---- reset
  top->clk = 0;
  top->rst_n = 0;
  top->imem_req_ready = 1;
  top->dmem_req_ready = 1;
  top->imem_rsp_valid = 0;
  top->dmem_rsp_valid = 0;
  for (int i = 0; i < 8; i++) {
    top->clk = 0; top->eval();
    top->clk = 1; top->eval();
  }
  top->rst_n = 1;

  auto fetch_word = [&](uint32_t addr) -> uint32_t {
    if (mem.contains(addr)) return mem.read32(addr);
    fault = true;
    std::fprintf(stderr, "cold_sim: bus fault, read outside memory at 0x%08x\n", addr);
    return 0;
  };

  const auto wall_start = std::chrono::steady_clock::now();

  while (!finished && !fault) {
    if (cycle >= opt.max_cycles) { timeout = true; break; }

    // ---- present bus responses computed in earlier cycles
    bool imem_rsp = !imem_q.empty() && imem_q.front().ready_cycle <= cycle;
    bool dmem_rsp = !dmem_q.empty() && dmem_q.front().ready_cycle <= cycle;
    top->imem_rsp_valid = imem_rsp;
    top->imem_rsp_data  = imem_rsp ? imem_q.front().data : 0;
    top->dmem_rsp_valid = dmem_rsp;
    top->dmem_rsp_data  = dmem_rsp ? dmem_q.front().data : 0;
    top->imem_req_ready = 1;
    top->dmem_req_ready = 1;

    top->clk = 0;
    top->eval();
#ifdef COLD_TRACE
    if (vcd) vcd->dump(uint64_t(cycle * 2));
#endif

    // ---- sample the probe (values are stable for this whole cycle)
    total.cycles++;
    uint32_t ev = top->probe_events;
    for (int i = 0; i < kEventCount; i++)
      if (ev & (1u << i)) total.events[i]++;
    if (top->probe_retire_valid) {
      total.instret++;
      if (clog)
        std::fprintf(clog, "%10" PRIu64 " %08x %08x\n", cycle,
                     top->probe_retire_pc, top->probe_retire_insn);
    }

    if (imem_rsp) imem_q.pop_front();
    if (dmem_rsp) dmem_q.pop_front();

    // ---- accept new requests
    if (top->imem_req_valid) {
      imem_q.push_back({cycle + uint64_t(opt.imem_latency), fetch_word(top->imem_req_addr)});
    }

    if (top->dmem_req_valid) {
      uint32_t addr  = top->dmem_req_addr;
      uint32_t wdata = top->dmem_req_wdata;
      uint8_t  be    = uint8_t(top->dmem_req_be);
      uint32_t rdata = 0;

      if (addr >= kMmioBase && addr < kMmioBase + kMmioSize) {
        uint32_t reg = addr - kMmioBase;
        if (top->dmem_req_we) {
          switch (reg) {
            case 0x00:
              std::fputc(int(wdata & 0xff), stdout);
              break;
            case 0x04:
              finished  = true;
              exit_code = int(int32_t(wdata));
              break;
            case 0x08:
              if (wdata & 1) {          // begin region of interest
                roi_start  = total;
                roi_active = true;
                roi_seen   = true;
              } else if (roi_active) {  // end region of interest
                Counters d = total - roi_start;
                roi.cycles += d.cycles;
                roi.instret += d.instret;
                for (int i = 0; i < kEventCount; i++) roi.events[i] += d.events[i];
                roi_active = false;
              }
              break;
            default:
              break;
          }
        } else if (reg == 0x0c) {
          rdata = uint32_t(cycle);
        }
      } else if (mem.contains(addr)) {
        if (top->dmem_req_we) {
          mem.write32(addr, wdata, be);
          // riscv-tests signal their verdict by storing to `tohost`
          if (tohost && addr == (tohost & ~3u)) {
            uint32_t v = mem.read32(tohost & ~3u);
            if (v == 1) { finished = true; exit_code = 0; }
            else if (v & 1) { finished = true; exit_code = int(v >> 1); }
          }
        } else {
          rdata = mem.read32(addr);
        }
      } else {
        fault = true;
        std::fprintf(stderr, "cold_sim: bus fault, %s outside memory at 0x%08x\n",
                     top->dmem_req_we ? "write" : "read", addr);
      }

      dmem_q.push_back({cycle + uint64_t(opt.dmem_latency), rdata});
    }

    top->clk = 1;
    top->eval();
#ifdef COLD_TRACE
    if (vcd) vcd->dump(uint64_t(cycle * 2 + 1));
#endif
    cycle++;
  }

  // let the last stores land and the console flush
  const double seconds = std::chrono::duration<double>(
                             std::chrono::steady_clock::now() - wall_start).count();
  std::fflush(stdout);

  if (roi_active) {  // the program forgot to close the region
    Counters d = total - roi_start;
    roi.cycles += d.cycles;
    roi.instret += d.instret;
    for (int i = 0; i < kEventCount; i++) roi.events[i] += d.events[i];
  }

#ifdef COLD_TRACE
  if (vcd) { vcd->close(); delete vcd; }
#endif
  if (clog) std::fclose(clog);
  top->final();
  delete top;

  const char *status = fault ? "fault" : timeout ? "timeout" : exit_code == 0 ? "pass" : "fail";

  if (!opt.quiet) {
    std::fprintf(stderr,
        "%s/%s %s: %s  cycles=%" PRIu64 " instret=%" PRIu64 " ipc=%.3f  %.2fs (%.0f kHz)\n",
        opt.core_name.c_str(), opt.variant_name.c_str(), opt.elf.c_str(), status,
        total.cycles, total.instret,
        total.cycles ? double(total.instret) / double(total.cycles) : 0.0, seconds,
        seconds > 0 ? double(total.cycles) / seconds / 1e3 : 0.0);
  }

  if (!opt.json_path.empty()) {
    std::FILE *jf = std::fopen(opt.json_path.c_str(), "w");
    if (!jf) { std::fprintf(stderr, "cold_sim: cannot write %s\n", opt.json_path.c_str()); return 3; }
    std::fprintf(jf, "{\n");
    std::fprintf(jf, "  \"core\": \"%s\",\n", opt.core_name.c_str());
    std::fprintf(jf, "  \"variant\": \"%s\",\n", opt.variant_name.c_str());
    std::fprintf(jf, "  \"program\": \"%s\",\n", opt.elf.c_str());
    std::fprintf(jf, "  \"status\": \"%s\",\n", status);
    std::fprintf(jf, "  \"exit_code\": %d,\n", exit_code);
    std::fprintf(jf, "  \"imem_latency\": %d,\n", opt.imem_latency);
    std::fprintf(jf, "  \"dmem_latency\": %d,\n", opt.dmem_latency);
    std::fprintf(jf, "  \"has_roi\": %s,\n", roi_seen ? "true" : "false");
    write_counters_json(jf, "total", total, seconds);
    write_counters_json(jf, "roi", roi_seen ? roi : total, -1.0);
    std::fprintf(jf, "}\n");
    std::fclose(jf);
  }

  if (fault) return 3;
  if (timeout) return 2;
  return exit_code == 0 ? 0 : 1;
}
