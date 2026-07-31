// frost_muldiv -- RV32M multiply/divide unit with two area/latency knobs.
//
//   MUL_BITS : multiplier bits retired per cycle. 32 = one big combinational
//              multiplier (1 cycle, large, slow path), 8/4/2/1 = iterative
//              (32/MUL_BITS cycles, small).
//   DIV_BITS : quotient bits retired per cycle (restoring division).
//              1 = 32 cycles and tiny, 4 = 8 cycles and fat.
//
// This is the cheapest interesting experiment in the whole core: the two
// parameters trade cycles for area/frequency and every metric moves.
`include "cold_defs.svh"

module frost_muldiv #(
    parameter int MUL_BITS = 32,
    parameter int DIV_BITS = 1
) (
    input  logic        clk,
    input  logic        rst_n,

    input  logic        start,   // level: op sits in EX and has not been consumed
    input  logic        flush,   // squash whatever is in flight
    input  logic [2:0]  op,      // COLD_MD_*
    input  logic [31:0] a,
    input  logic [31:0] b,

    output logic        done,
    output logic [31:0] result
);

  localparam int MUL_STEPS = 32 / MUL_BITS;
  localparam int DIV_STEPS = 32 / DIV_BITS;

  logic is_div, a_signed, b_signed, want_high;
  assign is_div    = op[2];
  assign want_high = (op == COLD_MD_MULH) || (op == COLD_MD_MULHSU) || (op == COLD_MD_MULHU);
  assign a_signed  = (op == COLD_MD_MUL) || (op == COLD_MD_MULH) || (op == COLD_MD_MULHSU) ||
                     (op == COLD_MD_DIV) || (op == COLD_MD_REM);
  assign b_signed  = (op == COLD_MD_MUL) || (op == COLD_MD_MULH) ||
                     (op == COLD_MD_DIV) || (op == COLD_MD_REM);

  logic a_neg, b_neg;
  assign a_neg = a_signed & a[31];
  assign b_neg = b_signed & b[31];

  logic [31:0] a_mag, b_mag;
  assign a_mag = a_neg ? (~a + 32'd1) : a;
  assign b_mag = b_neg ? (~b + 32'd1) : b;

  // ---------------------------------------------------------------- multiply
  logic [63:0] mul_mag;
  logic        mul_done;

  generate
    if (MUL_BITS >= 32) begin : g_mul_comb
      assign mul_mag  = a_mag * b_mag;
      assign mul_done = 1'b1;
    end else begin : g_mul_iter
      logic [63:0] acc_q, mcand_q;
      logic [31:0] mplier_q;
      logic [7:0] mcnt_q;
      logic mbusy_q, mdone_q;

      logic [63:0] acc_n, mcand_n;
      logic [31:0] mplier_n;
      always_comb begin
        acc_n    = acc_q;
        mcand_n  = mcand_q;
        mplier_n = mplier_q;
        for (int j = 0; j < MUL_BITS; j++) begin
          if (mplier_n[0]) acc_n = acc_n + mcand_n;
          mcand_n  = {mcand_n[62:0], 1'b0};
          mplier_n = {1'b0, mplier_n[31:1]};
        end
      end

      always_ff @(posedge clk or negedge rst_n) begin
        if (!rst_n) begin
          mbusy_q <= 1'b0;
          mdone_q <= 1'b0;
          acc_q   <= 64'b0;
          mcnt_q  <= 8'b0;
          mcand_q <= 64'b0;
          mplier_q<= 32'b0;
        end else if (flush) begin
          mbusy_q <= 1'b0;
          mdone_q <= 1'b0;
        end else if (mdone_q) begin
          if (!start) mdone_q <= 1'b0;
        end else if (mbusy_q) begin
          acc_q    <= acc_n;
          mcand_q  <= mcand_n;
          mplier_q <= mplier_n;
          mcnt_q   <= mcnt_q - 1'b1;
          if (mcnt_q == 1) begin
            mbusy_q <= 1'b0;
            mdone_q <= 1'b1;
          end
        end else if (start && !is_div) begin
          acc_q    <= 64'b0;
          mcand_q  <= {32'b0, a_mag};
          mplier_q <= b_mag;
          mcnt_q   <= 8'(MUL_STEPS);
          mbusy_q  <= 1'b1;
        end
      end

      assign mul_mag  = acc_q;
      assign mul_done = mdone_q;
    end
  endgenerate

  logic [63:0] mul_signed;
  logic        mul_neg;
  assign mul_neg    = a_neg ^ b_neg;
  assign mul_signed = mul_neg ? (~mul_mag + 64'd1) : mul_mag;

  // ---------------------------------------------------------------- divide
  logic [31:0] quo_q, quo_n;
  logic [63:0] rem_q, rem_n;   // upper half is the running remainder
  logic [7:0] dcnt_q;
  logic [31:0] div_b_q;
  logic        dbusy_q, ddone_q;
  logic        d_neg_q, d_rem_neg_q, d_by_zero_q;
  logic [31:0] d_a_q;

  logic [32:0] shifted;
  always_comb begin
    rem_n   = rem_q;
    quo_n   = quo_q;
    shifted = 33'b0;
    for (int j = 0; j < DIV_BITS; j++) begin
      shifted = {rem_n[63:32], rem_n[31]}; // remainder shifted left by one bit
      rem_n   = {rem_n[62:0], 1'b0};
      quo_n   = {quo_n[30:0], 1'b0};
      if (shifted >= {1'b0, div_b_q}) begin
        rem_n[63:32] = shifted[31:0] - div_b_q;
        quo_n[0]     = 1'b1;
      end else begin
        rem_n[63:32] = shifted[31:0];
      end
    end
  end

  always_ff @(posedge clk or negedge rst_n) begin
    if (!rst_n) begin
      dbusy_q <= 1'b0;
      ddone_q <= 1'b0;
      rem_q   <= 64'b0;
      quo_q   <= 32'b0;
      dcnt_q  <= 8'b0;
      div_b_q <= 32'b0;
      d_neg_q <= 1'b0;
      d_rem_neg_q <= 1'b0;
      d_by_zero_q <= 1'b0;
      d_a_q   <= 32'b0;
    end else if (flush) begin
      dbusy_q <= 1'b0;
      ddone_q <= 1'b0;
    end else if (ddone_q) begin
      if (!start) ddone_q <= 1'b0;
    end else if (dbusy_q) begin
      rem_q  <= rem_n;
      quo_q  <= quo_n;
      dcnt_q <= dcnt_q - 1'b1;
      if (dcnt_q == 1) begin
        dbusy_q <= 1'b0;
        ddone_q <= 1'b1;
      end
    end else if (start && is_div) begin
      rem_q       <= {32'b0, a_mag};
      quo_q       <= 32'b0;
      div_b_q     <= b_mag;
      dcnt_q      <= 8'(DIV_STEPS);
      d_neg_q     <= a_neg ^ b_neg;
      d_rem_neg_q <= a_neg;
      d_by_zero_q <= (b == 32'b0);
      d_a_q       <= a;
      dbusy_q     <= 1'b1;
    end
  end

  logic [31:0] quo_fixed, rem_fixed;
  assign quo_fixed = d_neg_q     ? (~quo_q + 32'd1)        : quo_q;
  assign rem_fixed = d_rem_neg_q ? (~rem_q[63:32] + 32'd1) : rem_q[63:32];

  logic want_rem;
  assign want_rem = (op == COLD_MD_REM) || (op == COLD_MD_REMU);

  logic [31:0] div_result;
  always_comb begin
    if (d_by_zero_q) begin
      // RISC-V spec: x/0 = -1 (all ones), x%0 = x. No trap.
      div_result = want_rem ? d_a_q : 32'hFFFF_FFFF;
    end else begin
      div_result = want_rem ? rem_fixed : quo_fixed;
    end
  end

  // ---------------------------------------------------------------- outputs
  assign done   = is_div ? ddone_q : mul_done;
  assign result = is_div ? div_result
                         : (want_high ? mul_signed[63:32] : mul_signed[31:0]);

endmodule
