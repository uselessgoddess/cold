// cold_defs.svh -- shared constants for every core in the harness.
//
// Deliberately written in the portable subset of SystemVerilog (no packages,
// no enums, no structs in ports) so that the exact same sources are readable
// by Verilator, Yosys, Icarus and any commercial tool without a shim.

`ifndef COLD_DEFS_SVH
`define COLD_DEFS_SVH

// Not every core uses every constant; that is the point of a shared header.
/* verilator lint_off UNUSEDPARAM */

// ---------------------------------------------------------------------------
// ALU operations
// ---------------------------------------------------------------------------
localparam logic [3:0] COLD_ALU_ADD  = 4'd0;
localparam logic [3:0] COLD_ALU_SUB  = 4'd1;
localparam logic [3:0] COLD_ALU_SLL  = 4'd2;
localparam logic [3:0] COLD_ALU_SLT  = 4'd3;
localparam logic [3:0] COLD_ALU_SLTU = 4'd4;
localparam logic [3:0] COLD_ALU_XOR  = 4'd5;
localparam logic [3:0] COLD_ALU_SRL  = 4'd6;
localparam logic [3:0] COLD_ALU_SRA  = 4'd7;
localparam logic [3:0] COLD_ALU_OR   = 4'd8;
localparam logic [3:0] COLD_ALU_AND  = 4'd9;
localparam logic [3:0] COLD_ALU_B    = 4'd10; // pass operand B through (LUI)

// operand select
localparam logic [1:0] COLD_SRCA_RS1  = 2'd0;
localparam logic [1:0] COLD_SRCA_PC   = 2'd1;
localparam logic [1:0] COLD_SRCA_ZERO = 2'd2;

localparam logic COLD_SRCB_RS2 = 1'b0;
localparam logic COLD_SRCB_IMM = 1'b1;

// write-back source
localparam logic [1:0] COLD_WB_ALU  = 2'd0;
localparam logic [1:0] COLD_WB_MEM  = 2'd1;
localparam logic [1:0] COLD_WB_PC4  = 2'd2;
localparam logic [1:0] COLD_WB_CSR  = 2'd3;

// mul/div sub-operation (== funct3 of the M extension)
localparam logic [2:0] COLD_MD_MUL    = 3'd0;
localparam logic [2:0] COLD_MD_MULH   = 3'd1;
localparam logic [2:0] COLD_MD_MULHSU = 3'd2;
localparam logic [2:0] COLD_MD_MULHU  = 3'd3;
localparam logic [2:0] COLD_MD_DIV    = 3'd4;
localparam logic [2:0] COLD_MD_DIVU   = 3'd5;
localparam logic [2:0] COLD_MD_REM    = 3'd6;
localparam logic [2:0] COLD_MD_REMU   = 3'd7;

// CSR sub-operation
localparam logic [1:0] COLD_CSR_RW = 2'd1;
localparam logic [1:0] COLD_CSR_RS = 2'd2;
localparam logic [1:0] COLD_CSR_RC = 2'd3;

// ---------------------------------------------------------------------------
// Trap causes (mcause)
// ---------------------------------------------------------------------------
localparam logic [3:0] COLD_CAUSE_MISALIGNED_FETCH = 4'd0;
localparam logic [3:0] COLD_CAUSE_ILLEGAL_INSN     = 4'd2;
localparam logic [3:0] COLD_CAUSE_BREAKPOINT       = 4'd3;
localparam logic [3:0] COLD_CAUSE_MISALIGNED_LOAD  = 4'd4;
localparam logic [3:0] COLD_CAUSE_MISALIGNED_STORE = 4'd6;
localparam logic [3:0] COLD_CAUSE_ECALL_M          = 4'd11;

// ---------------------------------------------------------------------------
// Probe events.
//
// `probe_events` is a bit mask sampled by the testbench on *every* cycle; the
// simulator simply adds every set bit into a 64-bit counter. Bits [4:0] are
// therefore cycle counters ("how many cycles were lost to X"), the rest are
// event counters ("how many times did X happen").
//
// NOTE: this list is mirrored in sim/cold_events.h -- keep the two in sync,
// `cold doctor` checks it for you.
// ---------------------------------------------------------------------------
localparam int COLD_EV_STALL_FETCH  = 0;  // cycle: decode starved by the fetch unit
localparam int COLD_EV_STALL_HAZARD = 1;  // cycle: decode blocked by a data hazard
localparam int COLD_EV_STALL_MEM    = 2;  // cycle: memory stage waiting for the bus
localparam int COLD_EV_STALL_MULDIV = 3;  // cycle: execute waiting for mul/div
localparam int COLD_EV_FLUSH        = 4;  // cycle: front-end squashed by a redirect
localparam int COLD_EV_BRANCH       = 5;  // retired conditional branch
localparam int COLD_EV_BRANCH_TAKEN = 6;  // ... of which taken
localparam int COLD_EV_BRANCH_MISS  = 7;  // ... of which mispredicted
localparam int COLD_EV_JUMP         = 8;  // retired jal
localparam int COLD_EV_JUMP_IND     = 9;  // retired jalr
localparam int COLD_EV_LOAD         = 10; // retired load
localparam int COLD_EV_STORE        = 11; // retired store
localparam int COLD_EV_MUL          = 12; // retired multiply
localparam int COLD_EV_DIV          = 13; // retired divide/remainder
localparam int COLD_EV_CSR          = 14; // retired CSR access
localparam int COLD_EV_TRAP         = 15; // taken trap
localparam int COLD_EV_IMEM_REQ     = 16; // instruction bus request accepted
localparam int COLD_EV_DMEM_REQ     = 17; // data bus request accepted
localparam int COLD_EV_COUNT        = 18;

/* verilator lint_on UNUSEDPARAM */

`endif
