// frost_fetch -- decoupled instruction fetch with a credit-based request queue.
//
// The unit keeps up to CREDITS requests in flight so that a memory with a
// latency of CREDITS cycles still delivers one instruction per cycle. Taken
// branches are predicted here, at push time, which costs a single bubble
// instead of the three cycles a back-end redirect costs.
`include "cold_defs.svh"

module frost_fetch #(
    parameter logic [31:0] BOOT_ADDR   = 32'h0000_0000,
    parameter int          CREDITS     = 2,   // 1..8
    parameter int          BRANCH_PRED = 1,
    parameter int          BHT_BITS    = 6
) (
    input  logic        clk,
    input  logic        rst_n,

    // instruction bus
    output logic        imem_req_valid,
    input  logic        imem_req_ready,
    output logic [31:0] imem_req_addr,
    input  logic        imem_rsp_valid,
    input  logic [31:0] imem_rsp_data,

    // redirect from the back end (branch mispredict, trap, mret)
    input  logic        redirect_valid,
    input  logic [31:0] redirect_pc,

    // predictor update from the back end
    input  logic        update_valid,
    input  logic [31:0] update_pc,
    input  logic        update_taken,

    // instruction stream to decode
    output logic        out_valid,
    input  logic        out_ready,
    output logic [31:0] out_pc,
    output logic [31:0] out_insn,
    output logic        out_pred_taken,
    output logic [31:0] out_pred_target
);

  localparam logic [3:0] LAST  = 4'(CREDITS - 1);
  // exact index width for the two small arrays below (Verilator/Yosys both want
  // the index to be as wide as the array, no wider)
  localparam int         PTR_W = (CREDITS <= 2) ? 1 : $clog2(CREDITS);

  // ------------------------------------------------------------------ state
  logic [31:0] pc_q;        // next address to request
  logic [3:0]  inflight_q;  // requests without a response yet
  logic [3:0]  drop_q;      // leading responses that belong to a dead stream

  // request-address queue (in order, one entry per outstanding request)
  logic [31:0] rq_mem [0:CREDITS-1];
  logic [3:0]  rq_head_q, rq_tail_q;

  // instruction buffer
  logic [31:0] ob_pc   [0:CREDITS-1];
  logic [31:0] ob_insn [0:CREDITS-1];
  logic        ob_pred [0:CREDITS-1];
  logic [31:0] ob_tgt  [0:CREDITS-1];
  logic [3:0]  ob_head_q, ob_tail_q, ob_cnt_q;

  // ------------------------------------------------------------------ issue
  logic [4:0] occupancy;
  logic       can_issue, issue;

  assign occupancy = {1'b0, inflight_q - drop_q} + {1'b0, ob_cnt_q};
  assign can_issue = occupancy < 5'(CREDITS);
  assign issue     = imem_req_valid && imem_req_ready;

  assign imem_req_valid = can_issue && !redirect_valid;
  assign imem_req_addr  = pc_q;

  // ------------------------------------------------------------------ response
  logic rsp_stale, rsp_push;
  assign rsp_stale = imem_rsp_valid && (drop_q != 4'd0);
  assign rsp_push  = imem_rsp_valid && !rsp_stale && !redirect_valid;

  logic [31:0] rsp_pc;
  assign rsp_pc = rq_mem[rq_head_q[PTR_W-1:0]];

  // ------------------------------------------------------------------ predecode
  logic        pd_is_branch, pd_is_jal;
  logic [31:0] pd_imm_b, pd_imm_j, pd_target;
  logic        pd_bp_taken, pd_taken;

  assign pd_is_branch = (imem_rsp_data[6:0] == 7'b1100011);
  assign pd_is_jal    = (imem_rsp_data[6:0] == 7'b1101111);
  assign pd_imm_b = {{19{imem_rsp_data[31]}}, imem_rsp_data[31], imem_rsp_data[7],
                     imem_rsp_data[30:25], imem_rsp_data[11:8], 1'b0};
  assign pd_imm_j = {{11{imem_rsp_data[31]}}, imem_rsp_data[31], imem_rsp_data[19:12],
                     imem_rsp_data[20], imem_rsp_data[30:21], 1'b0};
  assign pd_target = rsp_pc + (pd_is_jal ? pd_imm_j : pd_imm_b);

  frost_bpred #(
      .MODE    (BRANCH_PRED),
      .BHT_BITS(BHT_BITS)
  ) u_bpred (
      .clk           (clk),
      .rst_n         (rst_n),
      .query_pc      (rsp_pc),
      .query_imm_sign(imem_rsp_data[31]),
      .query_taken   (pd_bp_taken),
      .update_valid  (update_valid),
      .update_pc     (update_pc),
      .update_taken  (update_taken)
  );

  assign pd_taken = pd_is_jal || (pd_is_branch && pd_bp_taken);

  // self redirect: the instruction being pushed is predicted taken
  logic self_redirect;
  assign self_redirect = rsp_push && pd_taken;

  // ------------------------------------------------------------------ output
  logic ob_pop;
  assign out_valid       = (ob_cnt_q != 4'd0);
  assign out_pc          = ob_pc[ob_head_q[PTR_W-1:0]];
  assign out_insn        = ob_insn[ob_head_q[PTR_W-1:0]];
  assign out_pred_taken  = ob_pred[ob_head_q[PTR_W-1:0]];
  assign out_pred_target = ob_tgt[ob_head_q[PTR_W-1:0]];
  assign ob_pop          = out_valid && out_ready;

  // ------------------------------------------------------------------ sequential
  logic [3:0] inflight_n;
  assign inflight_n = inflight_q + (issue ? 4'd1 : 4'd0) - (imem_rsp_valid ? 4'd1 : 4'd0);

  always_ff @(posedge clk or negedge rst_n) begin
    if (!rst_n) begin
      pc_q       <= BOOT_ADDR;
      inflight_q <= 4'd0;
      drop_q     <= 4'd0;
      rq_head_q  <= 4'd0;
      rq_tail_q  <= 4'd0;
      ob_head_q  <= 4'd0;
      ob_tail_q  <= 4'd0;
      ob_cnt_q   <= 4'd0;
    end else begin
      inflight_q <= inflight_n;

      // ---- request queue
      if (issue) begin
        rq_mem[rq_tail_q[PTR_W-1:0]] <= pc_q;
        rq_tail_q         <= (rq_tail_q == LAST) ? 4'd0 : rq_tail_q + 4'd1;
      end
      if (imem_rsp_valid) begin
        rq_head_q <= (rq_head_q == LAST) ? 4'd0 : rq_head_q + 4'd1;
      end

      // ---- program counter and stale accounting
      if (redirect_valid) begin
        pc_q   <= redirect_pc;
        drop_q <= inflight_n;
      end else if (self_redirect) begin
        pc_q   <= pd_target;
        drop_q <= inflight_n;
      end else begin
        if (issue)     pc_q   <= pc_q + 32'd4;
        if (rsp_stale) drop_q <= drop_q - 4'd1;
      end

      // ---- instruction buffer
      if (redirect_valid) begin
        ob_head_q <= 4'd0;
        ob_tail_q <= 4'd0;
        ob_cnt_q  <= 4'd0;
      end else begin
        if (rsp_push) begin
          ob_pc[ob_tail_q[PTR_W-1:0]]   <= rsp_pc;
          ob_insn[ob_tail_q[PTR_W-1:0]] <= imem_rsp_data;
          ob_pred[ob_tail_q[PTR_W-1:0]] <= pd_taken;
          ob_tgt[ob_tail_q[PTR_W-1:0]]  <= pd_target;
          ob_tail_q          <= (ob_tail_q == LAST) ? 4'd0 : ob_tail_q + 4'd1;
        end
        if (ob_pop) begin
          ob_head_q <= (ob_head_q == LAST) ? 4'd0 : ob_head_q + 4'd1;
        end
        ob_cnt_q <= ob_cnt_q + (rsp_push ? 4'd1 : 4'd0) - (ob_pop ? 4'd1 : 4'd0);
      end
    end
  end

endmodule
