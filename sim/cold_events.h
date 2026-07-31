// cold_events.h -- the C++ side of the probe event table.
//
// This list MUST match rtl/cold_defs.svh; `cold doctor` parses both files and
// refuses to run if they have drifted apart.
#pragma once

#include <cstdint>

namespace cold {

struct EventInfo {
  const char *name;
  const char *help;
  bool        is_cycle;  // true: "cycles lost to X", false: "times X happened"
};

// clang-format off
static const EventInfo kEvents[] = {
    {"stall_fetch",  "cycles decode was starved by the fetch unit",   true },
    {"stall_hazard", "cycles decode was blocked by a data hazard",    true },
    {"stall_mem",    "cycles the memory stage waited for the bus",    true },
    {"stall_muldiv", "cycles execute waited for the mul/div unit",    true },
    {"flush",        "cycles the front end was squashed",             false},
    {"branch",       "retired conditional branches",                  false},
    {"branch_taken", "retired conditional branches that were taken",  false},
    {"branch_miss",  "retired conditional branches mispredicted",     false},
    {"jump",         "retired jal",                                   false},
    {"jump_ind",     "retired jalr",                                  false},
    {"load",         "retired loads",                                 false},
    {"store",        "retired stores",                                false},
    {"mul",          "retired multiplies",                            false},
    {"div",          "retired divides/remainders",                    false},
    {"csr",          "retired CSR accesses",                          false},
    {"trap",         "taken traps",                                   false},
    {"imem_req",     "accepted instruction bus requests",             false},
    {"dmem_req",     "accepted data bus requests",                    false},
};
// clang-format on

static constexpr int kEventCount = int(sizeof(kEvents) / sizeof(kEvents[0]));

}  // namespace cold
