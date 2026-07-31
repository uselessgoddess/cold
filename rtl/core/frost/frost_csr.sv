// frost_csr -- machine-mode CSR file: enough of Zicsr for traps, for
// riscv-tests and for self-profiling software (rdcycle / rdinstret).
`include "cold_defs.svh"

module frost_csr (
    input  logic        clk,
    input  logic        rst_n,

    input  logic        instret,      // an instruction retired this cycle

    // access port, driven from EX (CSR instructions are serialising, so the
    // read and the write can safely happen in the same cycle)
    input  logic        acc_valid,
    input  logic [11:0] acc_addr,
    input  logic [1:0]  acc_op,
    input  logic [31:0] acc_wdata,
    input  logic        acc_write,    // 0 for a pure read (csrrs/csrrc with rs1=x0)
    output logic [31:0] acc_rdata,
    output logic        acc_illegal,

    // trap port, driven from WB (the commit point)
    input  logic        trap_valid,
    input  logic [31:0] trap_pc,
    input  logic [31:0] trap_cause,
    input  logic [31:0] trap_tval,
    input  logic        mret_valid,

    output logic [31:0] mtvec_o,
    output logic [31:0] mepc_o
);

  logic [63:0] mcycle_q, minstret_q;
  logic [31:0] mtvec_q, mepc_q, mcause_q, mtval_q, mscratch_q;
  logic        mstatus_mie_q, mstatus_mpie_q;

  assign mtvec_o = mtvec_q;
  assign mepc_o  = mepc_q;

  logic [31:0] mstatus;
  assign mstatus = {19'b0, 2'b11 /* MPP = M */, 3'b0, mstatus_mpie_q, 3'b0, mstatus_mie_q, 3'b0};

  // ------------------------------------------------------------------ read
  always_comb begin
    acc_rdata   = 32'b0;
    acc_illegal = 1'b0;
    unique case (acc_addr)
      12'h300: acc_rdata = mstatus;
      12'h301: acc_rdata = 32'h4000_1100;              // misa: RV32IM
      12'h304: acc_rdata = 32'b0;                      // mie   (no interrupts yet)
      12'h305: acc_rdata = mtvec_q;
      12'h340: acc_rdata = mscratch_q;
      12'h341: acc_rdata = mepc_q;
      12'h342: acc_rdata = mcause_q;
      12'h343: acc_rdata = mtval_q;
      12'h344: acc_rdata = 32'b0;                      // mip
      12'h310: acc_rdata = 32'b0;                      // mstatush
      12'hF11, 12'hF12, 12'hF13, 12'hF14: acc_rdata = 32'b0; // vendor/arch/impl/hart
      12'hB00, 12'hC00, 12'hC01: acc_rdata = mcycle_q[31:0];
      12'hB80, 12'hC80, 12'hC81: acc_rdata = mcycle_q[63:32];
      12'hB02, 12'hC02: acc_rdata = minstret_q[31:0];
      12'hB82, 12'hC82: acc_rdata = minstret_q[63:32];
      default: acc_illegal = acc_valid;
    endcase
    // the top two bits of the address say "read-only"; writing one is illegal
    if (acc_valid && acc_write && (acc_addr[11:10] == 2'b11)) acc_illegal = 1'b1;
  end

  // ------------------------------------------------------------------ write
  logic [31:0] wval;
  always_comb begin
    unique case (acc_op)
      COLD_CSR_RS: wval = acc_rdata |  acc_wdata;
      COLD_CSR_RC: wval = acc_rdata & ~acc_wdata;
      default:     wval = acc_wdata;
    endcase
  end

  logic do_write;
  assign do_write = acc_valid && acc_write && !acc_illegal;

  always_ff @(posedge clk or negedge rst_n) begin
    if (!rst_n) begin
      mcycle_q       <= 64'b0;
      minstret_q     <= 64'b0;
      mtvec_q        <= 32'b0;
      mepc_q         <= 32'b0;
      mcause_q       <= 32'b0;
      mtval_q        <= 32'b0;
      mscratch_q     <= 32'b0;
      mstatus_mie_q  <= 1'b0;
      mstatus_mpie_q <= 1'b0;
    end else begin
      mcycle_q <= mcycle_q + 64'd1;
      if (instret) minstret_q <= minstret_q + 64'd1;

      if (do_write) begin
        unique case (acc_addr)
          12'h300: begin
            mstatus_mie_q  <= wval[3];
            mstatus_mpie_q <= wval[7];
          end
          12'h305: mtvec_q    <= {wval[31:2], 2'b00}; // direct mode only
          12'h340: mscratch_q <= wval;
          12'h341: mepc_q     <= {wval[31:2], 2'b00};
          12'h342: mcause_q   <= wval;
          12'h343: mtval_q    <= wval;
          12'hB00: mcycle_q[31:0]    <= wval;
          12'hB80: mcycle_q[63:32]   <= wval;
          12'hB02: minstret_q[31:0]  <= wval;
          12'hB82: minstret_q[63:32] <= wval;
          default: ; // read-only or ignored
        endcase
      end

      // traps win over a CSR write in the same cycle: CSR instructions are
      // serialising, so the two can never actually collide.
      if (trap_valid) begin
        mepc_q         <= trap_pc;
        mcause_q       <= trap_cause;
        mtval_q        <= trap_tval;
        mstatus_mpie_q <= mstatus_mie_q;
        mstatus_mie_q  <= 1'b0;
      end else if (mret_valid) begin
        mstatus_mie_q  <= mstatus_mpie_q;
        mstatus_mpie_q <= 1'b1;
      end
    end
  end

endmodule
