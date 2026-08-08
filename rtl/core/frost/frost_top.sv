// cold_top -- the harness-facing wrapper for the `frost` core family.
//
// Every core in this repository presents *exactly* this module name, port list
// and parameter-free contract, which is what makes the C++ testbench, the
// synthesis flow and `cold compare` core-agnostic. A variant of a core is
// nothing but a set of parameter overrides (see cores.toml); the harness passes
// them to Verilator and Yosys as -G/chparam, so no file is ever generated.
//
// The wrapper is also the natural place to grow: put a cache, a bus arbiter or
// a hundred and twenty-eight cores in here and the harness will not notice.

// The contract is worth one lint waiver: the file is named after the core so
// that two cores can live in one repository, the module after the harness.
/* verilator lint_off DECLFILENAME */
module cold_top #(
    parameter logic [31:0] BOOT_ADDR     = 32'h8000_0000,
    parameter int          FORWARDING    = 1,
    parameter int          BRANCH_PRED   = 1,
    parameter int          BHT_BITS      = 6,
    parameter int          FETCH_CREDITS = 4,
    parameter int          MULDIV        = 1,
    parameter int          MUL_BITS      = 32,
    parameter int          DIV_BITS      = 1
) (
    input  logic        clk,
    input  logic        rst_n,

    output logic        imem_req_valid,
    input  logic        imem_req_ready,
    output logic [31:0] imem_req_addr,
    input  logic        imem_rsp_valid,
    input  logic [31:0] imem_rsp_data,

    output logic        dmem_req_valid,
    input  logic        dmem_req_ready,
    output logic [31:0] dmem_req_addr,
    output logic        dmem_req_we,
    output logic [3:0]  dmem_req_be,
    output logic [31:0] dmem_req_wdata,
    input  logic        dmem_rsp_valid,
    input  logic [31:0] dmem_rsp_data,

    output logic        probe_retire_valid,
    output logic [31:0] probe_retire_pc,
    output logic [31:0] probe_retire_insn,
    output logic [31:0] probe_events
);

  frost_core #(
      .BOOT_ADDR    (BOOT_ADDR),
      .FORWARDING   (FORWARDING),
      .BRANCH_PRED  (BRANCH_PRED),
      .BHT_BITS     (BHT_BITS),
      .FETCH_CREDITS(FETCH_CREDITS),
      .MULDIV       (MULDIV),
      .MUL_BITS     (MUL_BITS),
      .DIV_BITS     (DIV_BITS)
  ) u_core (
      .clk               (clk),
      .rst_n             (rst_n),
      .imem_req_valid    (imem_req_valid),
      .imem_req_ready    (imem_req_ready),
      .imem_req_addr     (imem_req_addr),
      .imem_rsp_valid    (imem_rsp_valid),
      .imem_rsp_data     (imem_rsp_data),
      .dmem_req_valid    (dmem_req_valid),
      .dmem_req_ready    (dmem_req_ready),
      .dmem_req_addr     (dmem_req_addr),
      .dmem_req_we       (dmem_req_we),
      .dmem_req_be       (dmem_req_be),
      .dmem_req_wdata    (dmem_req_wdata),
      .dmem_rsp_valid    (dmem_rsp_valid),
      .dmem_rsp_data     (dmem_rsp_data),
      .probe_retire_valid(probe_retire_valid),
      .probe_retire_pc   (probe_retire_pc),
      .probe_retire_insn (probe_retire_insn),
      .probe_events      (probe_events)
  );

endmodule
/* verilator lint_on DECLFILENAME */
