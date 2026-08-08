// frost -- a classic in-order 5-stage RV32IM_Zicsr core, written to be *edited*.
//
//   IF   frost_fetch: decoupled, credit based, predicts taken branches
//   ID   decode + register read + hazard detection
//   EX   ALU / mul-div / branch resolution / address generation / CSR access
//   MEM  data bus response and trap resolution (the commit point)
//   WB   register write-back and retirement
//
// Traps resolve in MEM rather than in WB on purpose: a store request leaves EX
// one cycle before the data reaches memory, so making MEM the commit point is
// what keeps exceptions precise without a store buffer.
//
// Every parameter below is a real experiment. Flip one, re-run `cold compare`
// and watch cycles, IPC, area and the estimated frequency move against each
// other.
`include "cold_defs.svh"

module frost_core #(
    parameter logic [31:0] BOOT_ADDR     = 32'h0000_0000,
    parameter int          FORWARDING    = 1,  // 0 = stall on every RAW hazard
    parameter int          BRANCH_PRED   = 1,  // 0 = never taken, 1 = BTFN, 2 = bimodal
    parameter int          BHT_BITS      = 6,  // bimodal table size = 2**BHT_BITS
    parameter int          FETCH_CREDITS = 4,  // instruction requests in flight (1..8)
    parameter int          MULDIV        = 1,  // RV32M present
    parameter int          MUL_BITS      = 32, // multiplier bits per cycle
    parameter int          DIV_BITS      = 1   // quotient bits per cycle
) (
    input  logic        clk,
    input  logic        rst_n,

    // instruction bus (request/response, in order; `req_ready` must not depend
    // combinationally on `req_valid`)
    output logic        imem_req_valid,
    input  logic        imem_req_ready,
    output logic [31:0] imem_req_addr,
    input  logic        imem_rsp_valid,
    input  logic [31:0] imem_rsp_data,

    // data bus, same contract
    output logic        dmem_req_valid,
    input  logic        dmem_req_ready,
    output logic [31:0] dmem_req_addr,
    output logic        dmem_req_we,
    output logic [3:0]  dmem_req_be,
    output logic [31:0] dmem_req_wdata,
    input  logic        dmem_rsp_valid,
    input  logic [31:0] dmem_rsp_data,

    // simulation probe (left dangling during synthesis)
    output logic        probe_retire_valid,
    output logic [31:0] probe_retire_pc,
    output logic [31:0] probe_retire_insn,
    output logic [31:0] probe_events
);

  // probe flags travelling down the pipe with each instruction
  localparam int PF_BRANCH  = 0;
  localparam int PF_TAKEN   = 1;
  localparam int PF_MISPRED = 2;
  localparam int PF_JAL     = 3;
  localparam int PF_JALR    = 4;
  localparam int PF_LOAD    = 5;
  localparam int PF_STORE   = 6;
  localparam int PF_MUL     = 7;
  localparam int PF_DIV     = 8;
  localparam int PF_CSR     = 9;
  localparam int PF_N       = 10;

  // ==========================================================================
  // declarations
  // ==========================================================================
  // --- IF
  logic        if_valid, if_ready, if_pred_taken;
  logic [31:0] if_pc, if_insn, if_pred_target;
  logic        redirect_valid;
  logic [31:0] redirect_pc;
  logic        bp_update_valid, bp_update_taken;
  logic [31:0] bp_update_pc;

  // --- ID
  logic [4:0]  d_rs1_addr, d_rs2_addr, d_rd_addr;
  logic        d_uses_rs1, d_uses_rs2;
  logic [31:0] d_imm;
  logic [3:0]  d_alu_op;
  logic [1:0]  d_src_a_sel;
  logic        d_src_b_sel;
  logic        d_rd_we;
  logic [1:0]  d_wb_sel;
  logic        d_is_load, d_is_store;
  logic [1:0]  d_mem_size;
  logic        d_mem_signed;
  logic        d_is_branch;
  logic [2:0]  d_br_op;
  logic        d_is_jal, d_is_jalr;
  logic        d_is_muldiv;
  logic [2:0]  d_md_op;
  logic        d_is_csr;
  logic [1:0]  d_csr_op;
  logic        d_csr_use_imm;
  logic [11:0] d_csr_addr;
  logic        d_is_ecall, d_is_ebreak, d_is_mret, d_is_fence, d_illegal;
  logic [31:0] rf_rs1_data, rf_rs2_data;

  // --- ID/EX
  logic        ex_valid;
  logic [31:0] ex_pc, ex_insn, ex_imm;
  logic [4:0]  ex_rs1_addr, ex_rs2_addr, ex_rd_addr;
  logic [31:0] ex_rs1_data, ex_rs2_data;
  logic [3:0]  ex_alu_op;
  logic [1:0]  ex_src_a_sel;
  logic        ex_src_b_sel;
  logic        ex_rd_we;
  logic [1:0]  ex_wb_sel;
  logic        ex_is_load, ex_is_store;
  logic [1:0]  ex_mem_size;
  logic        ex_mem_signed;
  logic        ex_is_branch;
  logic [2:0]  ex_br_op;
  logic        ex_is_jal, ex_is_jalr;
  logic        ex_is_muldiv;
  logic [2:0]  ex_md_op;
  logic        ex_is_csr, ex_csr_write, ex_csr_use_imm;
  logic [1:0]  ex_csr_op;
  logic [11:0] ex_csr_addr;
  logic        ex_is_mret;
  logic        ex_exc_valid;
  logic [3:0]  ex_exc_cause;
  logic [31:0] ex_exc_tval;
  logic        ex_pred_taken;
  logic [31:0] ex_pred_target;

  // --- EX/MEM
  logic            me_valid;
  logic [31:0]     me_pc, me_insn, me_result;
  logic [4:0]      me_rd_addr;
  logic            me_rd_we;
  logic            me_is_load, me_is_store;
  logic [1:0]      me_mem_size;
  logic            me_mem_signed;
  logic [1:0]      me_addr_lo;
  logic            me_exc_valid;
  logic [3:0]      me_exc_cause;
  logic [31:0]     me_exc_tval;
  logic            me_is_mret;
  logic [PF_N-1:0] me_pflags;

  // --- MEM/WB
  logic            wb_valid, wb_rd_we;
  logic [4:0]      wb_rd_addr;
  logic [31:0]     wb_data, wb_pc, wb_insn;
  logic [PF_N-1:0] wb_pflags;

  // --- control
  logic        mem_stall, md_stall, ex_stall, hazard, csr_wait, id_stall;
  logic        raw_rs1, raw_rs2, load_use;
  logic        id_fire, ex_fire, kill_ex, mem_issue, mispredict;
  logic [31:0] fwd_a, fwd_b, me_fwd_data, load_data;
  logic [31:0] alu_a, alu_b, alu_y, ex_result;
  logic        md_start, md_done;
  logic [31:0] md_result;
  logic        br_cond, br_taken;
  logic [31:0] br_target;
  logic [31:0] csr_rdata, csr_wdata, csr_mtvec, csr_mepc;
  logic        csr_illegal, csr_acc;
  logic        trap_commit, mret_commit;
  logic [31:0] trap_cause_v, trap_tval_v;
  logic [31:0] mem_addr;
  logic        misaligned;
  logic        ex_exc_any;
  logic [3:0]  ex_exc_cause_new;
  logic [31:0] ex_exc_tval_new;
  logic [PF_N-1:0] ex_pflags;
  logic [7:0]  ld_byte;
  logic [15:0] ld_half;

  // ==========================================================================
  // IF
  // ==========================================================================
  frost_fetch #(
      .BOOT_ADDR  (BOOT_ADDR),
      .CREDITS    (FETCH_CREDITS),
      .BRANCH_PRED(BRANCH_PRED),
      .BHT_BITS   (BHT_BITS)
  ) u_fetch (
      .clk            (clk),
      .rst_n          (rst_n),
      .imem_req_valid (imem_req_valid),
      .imem_req_ready (imem_req_ready),
      .imem_req_addr  (imem_req_addr),
      .imem_rsp_valid (imem_rsp_valid),
      .imem_rsp_data  (imem_rsp_data),
      .redirect_valid (redirect_valid),
      .redirect_pc    (redirect_pc),
      .update_valid   (bp_update_valid),
      .update_pc      (bp_update_pc),
      .update_taken   (bp_update_taken),
      .out_valid      (if_valid),
      .out_ready      (if_ready),
      .out_pc         (if_pc),
      .out_insn       (if_insn),
      .out_pred_taken (if_pred_taken),
      .out_pred_target(if_pred_target)
  );

  // ==========================================================================
  // ID
  // ==========================================================================
  frost_decode #(
      .MULDIV(MULDIV)
  ) u_decode (
      .insn       (if_insn),
      .rs1_addr   (d_rs1_addr),
      .rs2_addr   (d_rs2_addr),
      .rd_addr    (d_rd_addr),
      .uses_rs1   (d_uses_rs1),
      .uses_rs2   (d_uses_rs2),
      .imm        (d_imm),
      .alu_op     (d_alu_op),
      .src_a_sel  (d_src_a_sel),
      .src_b_sel  (d_src_b_sel),
      .rd_we      (d_rd_we),
      .wb_sel     (d_wb_sel),
      .is_load    (d_is_load),
      .is_store   (d_is_store),
      .mem_size   (d_mem_size),
      .mem_signed (d_mem_signed),
      .is_branch  (d_is_branch),
      .br_op      (d_br_op),
      .is_jal     (d_is_jal),
      .is_jalr    (d_is_jalr),
      .is_muldiv  (d_is_muldiv),
      .md_op      (d_md_op),
      .is_csr     (d_is_csr),
      .csr_op     (d_csr_op),
      .csr_use_imm(d_csr_use_imm),
      .csr_addr   (d_csr_addr),
      .is_ecall   (d_is_ecall),
      .is_ebreak  (d_is_ebreak),
      .is_mret    (d_is_mret),
      .is_fence   (d_is_fence),
      .illegal    (d_illegal)
  );

  frost_regfile u_regfile (
      .clk     (clk),
      .rst_n   (rst_n),
      .rs1_addr(d_rs1_addr),
      .rs1_data(rf_rs1_data),
      .rs2_addr(d_rs2_addr),
      .rs2_data(rf_rs2_data),
      .we      (wb_valid & wb_rd_we),
      .waddr   (wb_rd_addr),
      .wdata   (wb_data)
  );

  // ==========================================================================
  // hazards and stalls
  // ==========================================================================
  always_comb begin
    // FORWARDING = 0: any in-flight producer blocks the consumer. WB is covered
    // by the write-first register file.
    raw_rs1 = d_uses_rs1 && (d_rs1_addr != 5'd0) &&
              ((ex_valid && ex_rd_we && (ex_rd_addr == d_rs1_addr)) ||
               (me_valid && me_rd_we && (me_rd_addr == d_rs1_addr)));
    raw_rs2 = d_uses_rs2 && (d_rs2_addr != 5'd0) &&
              ((ex_valid && ex_rd_we && (ex_rd_addr == d_rs2_addr)) ||
               (me_valid && me_rd_we && (me_rd_addr == d_rs2_addr)));
    // FORWARDING = 1: only a load in EX cannot deliver its value in time.
    load_use = ex_valid && ex_is_load && (ex_rd_addr != 5'd0) &&
               ((d_uses_rs1 && (d_rs1_addr == ex_rd_addr)) ||
                (d_uses_rs2 && (d_rs2_addr == ex_rd_addr)));

    hazard = if_valid && ((FORWARDING != 0) ? load_use : (raw_rs1 || raw_rs2));
  end

  // CSR instructions are serialising: they wait until the pipe ahead of them is
  // empty, which lets the CSR file be read and written in a single EX cycle and
  // keeps mcycle/minstret exact.
  assign csr_wait = if_valid && d_is_csr && (ex_valid || me_valid || wb_valid);

  assign id_stall = ex_stall || hazard || csr_wait;
  assign if_ready = !id_stall;
  assign id_fire  = if_valid && if_ready;
  assign ex_fire  = ex_valid && !ex_stall;

  // ==========================================================================
  // EX
  // ==========================================================================
  always_comb begin
    fwd_a = ex_rs1_data;
    fwd_b = ex_rs2_data;
    if (FORWARDING != 0) begin
      if (me_valid && me_rd_we && (me_rd_addr != 5'd0) && (me_rd_addr == ex_rs1_addr))
        fwd_a = me_fwd_data;
      else if (wb_valid && wb_rd_we && (wb_rd_addr != 5'd0) && (wb_rd_addr == ex_rs1_addr))
        fwd_a = wb_data;

      if (me_valid && me_rd_we && (me_rd_addr != 5'd0) && (me_rd_addr == ex_rs2_addr))
        fwd_b = me_fwd_data;
      else if (wb_valid && wb_rd_we && (wb_rd_addr != 5'd0) && (wb_rd_addr == ex_rs2_addr))
        fwd_b = wb_data;
    end
  end

  always_comb begin
    unique case (ex_src_a_sel)
      COLD_SRCA_PC:   alu_a = ex_pc;
      COLD_SRCA_ZERO: alu_a = 32'b0;
      default:        alu_a = fwd_a;
    endcase
    alu_b = (ex_src_b_sel == COLD_SRCB_IMM) ? ex_imm : fwd_b;
  end

  frost_alu u_alu (
      .op(ex_alu_op),
      .a (alu_a),
      .b (alu_b),
      .y (alu_y)
  );

  // ---- mul / div
  generate
    if (MULDIV != 0) begin : g_muldiv
      frost_muldiv #(
          .MUL_BITS(MUL_BITS),
          .DIV_BITS(DIV_BITS)
      ) u_muldiv (
          .clk   (clk),
          .rst_n (rst_n),
          .start (md_start),
          .flush (ex_fire),   // release the unit as the instruction leaves EX
          .op    (ex_md_op),
          .a     (fwd_a),
          .b     (fwd_b),
          .done  (md_done),
          .result(md_result)
      );
    end else begin : g_no_muldiv
      assign md_done   = 1'b1;
      assign md_result = 32'b0;
    end
  endgenerate

  assign md_start = ex_valid && ex_is_muldiv && !ex_exc_valid;
  assign md_stall = md_start && !md_done;

  // ---- branch resolution
  always_comb begin
    unique case (ex_br_op)
      3'b000:  br_cond = (fwd_a == fwd_b);                   // beq
      3'b001:  br_cond = (fwd_a != fwd_b);                   // bne
      3'b100:  br_cond = ($signed(fwd_a) <  $signed(fwd_b)); // blt
      3'b101:  br_cond = ($signed(fwd_a) >= $signed(fwd_b)); // bge
      3'b110:  br_cond = (fwd_a <  fwd_b);                   // bltu
      3'b111:  br_cond = (fwd_a >= fwd_b);                   // bgeu
      default: br_cond = 1'b0;
    endcase
    br_taken = (ex_is_branch && br_cond) || ex_is_jal || ex_is_jalr;
  end

  assign br_target  = ex_is_jalr ? ((fwd_a + ex_imm) & 32'hFFFF_FFFE)
                                 : (ex_pc + ex_imm);
  assign mispredict = ex_valid && !ex_exc_valid &&
                      (ex_is_branch || ex_is_jal || ex_is_jalr) &&
                      ((br_taken != ex_pred_taken) ||
                       (br_taken && (br_target != ex_pred_target)));

  // ---- CSR access
  assign csr_acc   = ex_valid && ex_is_csr && !ex_exc_valid;
  assign csr_wdata = ex_csr_use_imm ? ex_imm : fwd_a;

  frost_csr u_csr (
      .clk        (clk),
      .rst_n      (rst_n),
      .instret    (wb_valid),
      .acc_valid  (csr_acc),
      .acc_addr   (ex_csr_addr),
      .acc_op     (ex_csr_op),
      .acc_wdata  (csr_wdata),
      .acc_write  (ex_csr_write),
      .acc_rdata  (csr_rdata),
      .acc_illegal(csr_illegal),
      .trap_valid (trap_commit),
      .trap_pc    (me_pc),
      .trap_cause (trap_cause_v),
      .trap_tval  (trap_tval_v),
      .mret_valid (mret_commit),
      .mtvec_o    (csr_mtvec),
      .mepc_o     (csr_mepc)
  );

  // ---- address generation and the exceptions raised in EX
  assign mem_addr = fwd_a + ex_imm;

  always_comb begin
    unique case (ex_mem_size)
      2'b00:   misaligned = 1'b0;
      2'b01:   misaligned = mem_addr[0];
      default: misaligned = (mem_addr[1:0] != 2'b00);
    endcase
  end

  always_comb begin
    ex_exc_any       = ex_exc_valid;
    ex_exc_cause_new = ex_exc_cause;
    ex_exc_tval_new  = ex_exc_tval;
    if (!ex_exc_valid && ex_valid) begin
      if (ex_is_csr && csr_illegal) begin
        ex_exc_any       = 1'b1;
        ex_exc_cause_new = COLD_CAUSE_ILLEGAL_INSN;
        ex_exc_tval_new  = ex_insn;
      end else if ((ex_is_load || ex_is_store) && misaligned) begin
        ex_exc_any       = 1'b1;
        ex_exc_cause_new = ex_is_store ? COLD_CAUSE_MISALIGNED_STORE
                                       : COLD_CAUSE_MISALIGNED_LOAD;
        ex_exc_tval_new  = mem_addr;
      end else if (br_taken && (br_target[1:0] != 2'b00)) begin
        ex_exc_any       = 1'b1;
        ex_exc_cause_new = COLD_CAUSE_MISALIGNED_FETCH;
        ex_exc_tval_new  = br_target;
      end
    end
  end

  // ---- data bus request, issued as the instruction leaves EX. `trap_commit`
  // gates it so a younger store can never overtake an older trapping
  // instruction sitting in MEM.
  assign mem_issue = ex_valid && (ex_is_load || ex_is_store) && !ex_exc_any &&
                     !mem_stall && !trap_commit && !mret_commit;

  assign dmem_req_valid = mem_issue;
  assign dmem_req_addr  = {mem_addr[31:2], 2'b00};
  assign dmem_req_we    = ex_is_store;

  always_comb begin
    unique case (ex_mem_size)
      2'b00: begin
        dmem_req_be    = 4'b0001 << mem_addr[1:0];
        dmem_req_wdata = {4{fwd_b[7:0]}};
      end
      2'b01: begin
        dmem_req_be    = mem_addr[1] ? 4'b1100 : 4'b0011;
        dmem_req_wdata = {2{fwd_b[15:0]}};
      end
      default: begin
        dmem_req_be    = 4'b1111;
        dmem_req_wdata = fwd_b;
      end
    endcase
  end

  assign ex_stall = mem_stall || md_stall || (mem_issue && !dmem_req_ready);

  always_comb begin
    unique case (ex_wb_sel)
      COLD_WB_PC4: ex_result = ex_pc + 32'd4;
      COLD_WB_CSR: ex_result = csr_rdata;
      default:     ex_result = ex_is_muldiv ? md_result : alu_y;
    endcase
  end

  always_comb begin
    ex_pflags             = '0;
    ex_pflags[PF_BRANCH]  = ex_is_branch;
    ex_pflags[PF_TAKEN]   = ex_is_branch && br_taken;
    ex_pflags[PF_MISPRED] = mispredict;
    ex_pflags[PF_JAL]     = ex_is_jal;
    ex_pflags[PF_JALR]    = ex_is_jalr;
    ex_pflags[PF_LOAD]    = ex_is_load;
    ex_pflags[PF_STORE]   = ex_is_store;
    ex_pflags[PF_MUL]     = ex_is_muldiv && !ex_md_op[2];
    ex_pflags[PF_DIV]     = ex_is_muldiv &&  ex_md_op[2];
    ex_pflags[PF_CSR]     = ex_is_csr;
  end

  // ==========================================================================
  // MEM
  // ==========================================================================
  assign mem_stall = me_valid && (me_is_load || me_is_store) && !dmem_rsp_valid;

  always_comb begin
    ld_byte = dmem_rsp_data[8*me_addr_lo +: 8];
    ld_half = me_addr_lo[1] ? dmem_rsp_data[31:16] : dmem_rsp_data[15:0];
    unique case (me_mem_size)
      2'b00:   load_data = me_mem_signed ? {{24{ld_byte[7]}},  ld_byte} : {24'b0, ld_byte};
      2'b01:   load_data = me_mem_signed ? {{16{ld_half[15]}}, ld_half} : {16'b0, ld_half};
      default: load_data = dmem_rsp_data;
    endcase
  end

  assign me_fwd_data = me_is_load ? load_data : me_result;

  assign trap_commit  = me_valid && me_exc_valid && !mem_stall;
  assign mret_commit  = me_valid && me_is_mret && !me_exc_valid && !mem_stall;
  assign trap_cause_v = {28'b0, me_exc_cause};
  assign trap_tval_v  = me_exc_tval;
  assign kill_ex      = trap_commit || mret_commit;

  // ==========================================================================
  // redirects
  // ==========================================================================
  always_comb begin
    if (trap_commit) begin
      redirect_valid = 1'b1;
      redirect_pc    = csr_mtvec;
    end else if (mret_commit) begin
      redirect_valid = 1'b1;
      redirect_pc    = csr_mepc;
    end else if (mispredict && !ex_stall) begin
      redirect_valid = 1'b1;
      redirect_pc    = br_taken ? br_target : (ex_pc + 32'd4);
    end else begin
      redirect_valid = 1'b0;
      redirect_pc    = 32'b0;
    end
  end

  assign bp_update_valid = ex_valid && ex_is_branch && !ex_stall && !kill_ex && !ex_exc_valid;
  assign bp_update_pc    = ex_pc;
  assign bp_update_taken = br_taken;

  // ==========================================================================
  // pipeline registers
  // ==========================================================================
  always_ff @(posedge clk or negedge rst_n) begin
    if (!rst_n) begin
      ex_valid <= 1'b0;
    end else if (!ex_stall) begin
      if (redirect_valid || !id_fire) begin
        ex_valid <= 1'b0;
      end else begin
        ex_valid       <= 1'b1;
        ex_pc          <= if_pc;
        ex_insn        <= if_insn;
        ex_imm         <= d_imm;
        ex_rs1_addr    <= d_rs1_addr;
        ex_rs2_addr    <= d_rs2_addr;
        ex_rd_addr     <= d_rd_addr;
        ex_rs1_data    <= rf_rs1_data;
        ex_rs2_data    <= rf_rs2_data;
        ex_alu_op      <= d_alu_op;
        ex_src_a_sel   <= d_src_a_sel;
        ex_src_b_sel   <= d_src_b_sel;
        ex_rd_we       <= d_rd_we;
        ex_wb_sel      <= d_wb_sel;
        ex_is_load     <= d_is_load;
        ex_is_store    <= d_is_store;
        ex_mem_size    <= d_mem_size;
        ex_mem_signed  <= d_mem_signed;
        ex_is_branch   <= d_is_branch;
        ex_br_op       <= d_br_op;
        ex_is_jal      <= d_is_jal;
        ex_is_jalr     <= d_is_jalr;
        ex_is_muldiv   <= d_is_muldiv;
        ex_md_op       <= d_md_op;
        ex_is_csr      <= d_is_csr;
        ex_csr_op      <= d_csr_op;
        ex_csr_addr    <= d_csr_addr;
        ex_csr_use_imm <= d_csr_use_imm;
        // csrrs/csrrc with rs1 = x0 (or uimm = 0) must not write at all
        ex_csr_write   <= d_is_csr && ((d_csr_op == COLD_CSR_RW) || (d_rs1_addr != 5'd0));
        ex_is_mret     <= d_is_mret;
        ex_pred_taken  <= if_pred_taken;
        ex_pred_target <= if_pred_target;
        ex_exc_valid   <= d_illegal || d_is_ecall || d_is_ebreak;
        ex_exc_cause   <= d_illegal  ? COLD_CAUSE_ILLEGAL_INSN :
                          d_is_ecall ? COLD_CAUSE_ECALL_M : COLD_CAUSE_BREAKPOINT;
        ex_exc_tval    <= d_illegal ? if_insn : 32'b0;
      end
    end else if (kill_ex) begin
      ex_valid <= 1'b0;
    end else begin
      // Sticky forwarding. A forwarded value is only on the bus for as long as
      // its producer sits in MEM or WB; an instruction that stalls in EX for
      // longer than that (a multi-cycle divide, a slow memory) would watch its
      // operands revert to the stale values the register file handed out in ID.
      // Writing the resolved values back into the ID/EX register keeps them.
      ex_rs1_data <= fwd_a;
      ex_rs2_data <= fwd_b;
    end
  end

  always_ff @(posedge clk or negedge rst_n) begin
    if (!rst_n) begin
      me_valid <= 1'b0;
    end else if (!mem_stall) begin
      if (kill_ex || !ex_fire) begin
        me_valid <= 1'b0;
      end else begin
        me_valid      <= 1'b1;
        me_pc         <= ex_pc;
        me_insn       <= ex_insn;
        me_result     <= ex_result;
        me_rd_addr    <= ex_rd_addr;
        me_rd_we      <= ex_rd_we;
        me_is_load    <= ex_is_load  && !ex_exc_any;
        me_is_store   <= ex_is_store && !ex_exc_any;
        me_mem_size   <= ex_mem_size;
        me_mem_signed <= ex_mem_signed;
        me_addr_lo    <= mem_addr[1:0];
        me_exc_valid  <= ex_exc_any;
        me_exc_cause  <= ex_exc_cause_new;
        me_exc_tval   <= ex_exc_tval_new;
        me_is_mret    <= ex_is_mret;
        me_pflags     <= ex_pflags;
      end
    end
  end

  always_ff @(posedge clk or negedge rst_n) begin
    if (!rst_n) begin
      wb_valid <= 1'b0;
    end else if (mem_stall || !me_valid || me_exc_valid) begin
      wb_valid <= 1'b0;   // a trapping instruction never retires
    end else begin
      wb_valid   <= 1'b1;
      wb_pc      <= me_pc;
      wb_insn    <= me_insn;
      wb_rd_addr <= me_rd_addr;
      wb_rd_we   <= me_rd_we;
      wb_data    <= me_fwd_data;
      wb_pflags  <= me_pflags;
    end
  end

  // ==========================================================================
  // probe
  // ==========================================================================
  assign probe_retire_valid = wb_valid;
  assign probe_retire_pc    = wb_pc;
  assign probe_retire_insn  = wb_insn;

  always_comb begin
    probe_events = 32'b0;
    probe_events[COLD_EV_STALL_FETCH]  = !if_valid && !ex_stall;
    probe_events[COLD_EV_STALL_HAZARD] = hazard && !ex_stall;
    probe_events[COLD_EV_STALL_MEM]    = mem_stall;
    probe_events[COLD_EV_STALL_MULDIV] = md_stall;
    probe_events[COLD_EV_FLUSH]        = redirect_valid;
    probe_events[COLD_EV_BRANCH]       = wb_valid && wb_pflags[PF_BRANCH];
    probe_events[COLD_EV_BRANCH_TAKEN] = wb_valid && wb_pflags[PF_TAKEN];
    probe_events[COLD_EV_BRANCH_MISS]  = wb_valid && wb_pflags[PF_MISPRED];
    probe_events[COLD_EV_JUMP]         = wb_valid && wb_pflags[PF_JAL];
    probe_events[COLD_EV_JUMP_IND]     = wb_valid && wb_pflags[PF_JALR];
    probe_events[COLD_EV_LOAD]         = wb_valid && wb_pflags[PF_LOAD];
    probe_events[COLD_EV_STORE]        = wb_valid && wb_pflags[PF_STORE];
    probe_events[COLD_EV_MUL]          = wb_valid && wb_pflags[PF_MUL];
    probe_events[COLD_EV_DIV]          = wb_valid && wb_pflags[PF_DIV];
    probe_events[COLD_EV_CSR]          = wb_valid && wb_pflags[PF_CSR];
    probe_events[COLD_EV_TRAP]         = trap_commit;
    probe_events[COLD_EV_IMEM_REQ]     = imem_req_valid && imem_req_ready;
    probe_events[COLD_EV_DMEM_REQ]     = dmem_req_valid && dmem_req_ready;
  end

  // decoder outputs that need no logic here (fence is a nop for this core)
  logic unused;
  assign unused = &{1'b0, d_is_fence, ex_md_op};

endmodule
