// frost_bpred -- direction predictor for conditional branches.
//
//   MODE 0 : always not-taken (cheapest, worst)
//   MODE 1 : static backward-taken / forward-not-taken (free, surprisingly good)
//   MODE 2 : bimodal 2-bit saturating counters indexed by PC
//
// The predicted *target* is computed by the fetch unit from the pre-decoded
// immediate, so no BTB is needed for direct branches. JALR stays unpredicted.
module frost_bpred #(
    parameter int MODE     = 1,
    parameter int BHT_BITS = 6
) (
    input  logic        clk,
    input  logic        rst_n,

    input  logic [31:0] query_pc,
    input  logic        query_imm_sign, // 1 = backward branch
    output logic        query_taken,

    input  logic        update_valid,
    input  logic [31:0] update_pc,
    input  logic        update_taken
);

  generate
    if (MODE == 0) begin : g_never
      assign query_taken = 1'b0;
      logic unused;
      assign unused = &{1'b0, clk, rst_n, query_pc, query_imm_sign,
                        update_valid, update_pc, update_taken};
    end else if (MODE == 1) begin : g_btfn
      assign query_taken = query_imm_sign;
      logic unused;
      assign unused = &{1'b0, clk, rst_n, query_pc, update_valid, update_pc, update_taken};
    end else begin : g_bimodal
      localparam int ENTRIES = 1 << BHT_BITS;

      logic [1:0] bht [0:ENTRIES-1];
      logic [BHT_BITS-1:0] qidx, uidx;

      assign qidx = query_pc[BHT_BITS+1:2];
      assign uidx = update_pc[BHT_BITS+1:2];

      always_ff @(posedge clk or negedge rst_n) begin
        if (!rst_n) begin
          // Blocking, and deliberately so: a non-blocking assignment to an
          // array inside a loop is what Verilator calls BLKLOOPINIT, and it
          // refuses the table sizes it cannot unroll (BHT_BITS = 8 is already
          // too big for 5.020). Nothing else in this block reads bht, so the
          // two are equivalent here -- and this way every table size builds on
          // every version.
          for (int i = 0; i < ENTRIES; i++) bht[i] = 2'b01; // weakly not-taken
        end else if (update_valid) begin
          if (update_taken) begin
            if (bht[uidx] != 2'b11) bht[uidx] <= bht[uidx] + 2'b01;
          end else begin
            if (bht[uidx] != 2'b00) bht[uidx] <= bht[uidx] - 2'b01;
          end
        end
      end

      assign query_taken = bht[qidx][1];

      logic unused;
      assign unused = &{1'b0, query_imm_sign, query_pc, update_pc};
    end
  endgenerate

endmodule
