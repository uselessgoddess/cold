// frost_decode -- purely combinational RV32IM_Zicsr instruction decoder.
`include "cold_defs.svh"

module frost_decode #(
    parameter int MULDIV = 1
) (
    input  logic [31:0] insn,

    output logic [4:0]  rs1_addr,
    output logic [4:0]  rs2_addr,
    output logic [4:0]  rd_addr,
    output logic        uses_rs1,
    output logic        uses_rs2,
    output logic [31:0] imm,

    output logic [3:0]  alu_op,
    output logic [1:0]  src_a_sel,
    output logic        src_b_sel,

    output logic        rd_we,
    output logic [1:0]  wb_sel,

    output logic        is_load,
    output logic        is_store,
    output logic [1:0]  mem_size,   // 0=byte 1=half 2=word
    output logic        mem_signed,

    output logic        is_branch,
    output logic [2:0]  br_op,      // funct3 of BRANCH
    output logic        is_jal,
    output logic        is_jalr,

    output logic        is_muldiv,
    output logic [2:0]  md_op,

    output logic        is_csr,
    output logic [1:0]  csr_op,
    output logic        csr_use_imm,
    output logic [11:0] csr_addr,

    output logic        is_ecall,
    output logic        is_ebreak,
    output logic        is_mret,
    output logic        is_fence,
    output logic        illegal
);

  logic [6:0] opcode;
  logic [2:0] funct3;
  logic [6:0] funct7;

  assign opcode = insn[6:0];
  assign funct3 = insn[14:12];
  assign funct7 = insn[31:25];

  assign rs1_addr = insn[19:15];
  assign rs2_addr = insn[24:20];
  assign rd_addr  = insn[11:7];
  assign csr_addr = insn[31:20];
  assign br_op    = funct3;
  assign md_op    = funct3;

  // ---------------------------------------------------------------- immediates
  logic [31:0] imm_i, imm_s, imm_b, imm_u, imm_j;
  assign imm_i = {{20{insn[31]}}, insn[31:20]};
  assign imm_s = {{20{insn[31]}}, insn[31:25], insn[11:7]};
  assign imm_b = {{19{insn[31]}}, insn[31], insn[7], insn[30:25], insn[11:8], 1'b0};
  assign imm_u = {insn[31:12], 12'b0};
  assign imm_j = {{11{insn[31]}}, insn[31], insn[19:12], insn[20], insn[30:21], 1'b0};

  // shift amount encoded in the I-immediate needs the funct7 check below
  logic shift_imm_ok;
  assign shift_imm_ok = (funct7 == 7'b0000000) ||
                        ((funct7 == 7'b0100000) && (funct3 == 3'b101));

  always_comb begin
    // defaults: a nop-shaped bubble that writes nothing
    imm         = imm_i;
    alu_op      = COLD_ALU_ADD;
    src_a_sel   = COLD_SRCA_RS1;
    src_b_sel   = COLD_SRCB_IMM;
    uses_rs1    = 1'b0;
    uses_rs2    = 1'b0;
    rd_we       = 1'b0;
    wb_sel      = COLD_WB_ALU;
    is_load     = 1'b0;
    is_store    = 1'b0;
    mem_size    = funct3[1:0];
    mem_signed  = ~funct3[2];
    is_branch   = 1'b0;
    is_jal      = 1'b0;
    is_jalr     = 1'b0;
    is_muldiv   = 1'b0;
    is_csr      = 1'b0;
    csr_op      = 2'd0;
    csr_use_imm = funct3[2];
    is_ecall    = 1'b0;
    is_ebreak   = 1'b0;
    is_mret     = 1'b0;
    is_fence    = 1'b0;
    illegal     = 1'b0;

    unique case (opcode)
      // ------------------------------------------------------------- LUI/AUIPC
      7'b0110111: begin // LUI
        imm       = imm_u;
        alu_op    = COLD_ALU_B;
        src_a_sel = COLD_SRCA_ZERO;
        rd_we     = 1'b1;
      end
      7'b0010111: begin // AUIPC
        imm       = imm_u;
        alu_op    = COLD_ALU_ADD;
        src_a_sel = COLD_SRCA_PC;
        rd_we     = 1'b1;
      end

      // ------------------------------------------------------------- jumps
      7'b1101111: begin // JAL
        imm    = imm_j;
        is_jal = 1'b1;
        rd_we  = 1'b1;
        wb_sel = COLD_WB_PC4;
      end
      7'b1100111: begin // JALR
        if (funct3 != 3'b000) begin
          illegal = 1'b1;
        end else begin
          imm      = imm_i;
          is_jalr  = 1'b1;
          uses_rs1 = 1'b1;
          rd_we    = 1'b1;
          wb_sel   = COLD_WB_PC4;
        end
      end

      // ------------------------------------------------------------- branches
      7'b1100011: begin
        if (funct3 == 3'b010 || funct3 == 3'b011) begin
          illegal = 1'b1;
        end else begin
          imm       = imm_b;
          is_branch = 1'b1;
          uses_rs1  = 1'b1;
          uses_rs2  = 1'b1;
        end
      end

      // ------------------------------------------------------------- loads
      7'b0000011: begin
        if (funct3 == 3'b011 || funct3 == 3'b110 || funct3 == 3'b111) begin
          illegal = 1'b1;
        end else begin
          imm      = imm_i;
          is_load  = 1'b1;
          uses_rs1 = 1'b1;
          rd_we    = 1'b1;
          wb_sel   = COLD_WB_MEM;
        end
      end

      // ------------------------------------------------------------- stores
      7'b0100011: begin
        if (funct3[2] || funct3[1:0] == 2'b11) begin
          illegal = 1'b1;
        end else begin
          imm      = imm_s;
          is_store = 1'b1;
          uses_rs1 = 1'b1;
          uses_rs2 = 1'b1;
        end
      end

      // ------------------------------------------------------------- OP-IMM
      7'b0010011: begin
        imm      = imm_i;
        uses_rs1 = 1'b1;
        rd_we    = 1'b1;
        unique case (funct3)
          3'b000: alu_op = COLD_ALU_ADD;
          3'b010: alu_op = COLD_ALU_SLT;
          3'b011: alu_op = COLD_ALU_SLTU;
          3'b100: alu_op = COLD_ALU_XOR;
          3'b110: alu_op = COLD_ALU_OR;
          3'b111: alu_op = COLD_ALU_AND;
          3'b001: begin
            alu_op  = COLD_ALU_SLL;
            illegal = (funct7 != 7'b0000000);
          end
          3'b101: begin
            alu_op  = funct7[5] ? COLD_ALU_SRA : COLD_ALU_SRL;
            illegal = !shift_imm_ok;
          end
          default: illegal = 1'b1;
        endcase
      end

      // ------------------------------------------------------------- OP
      7'b0110011: begin
        uses_rs1  = 1'b1;
        uses_rs2  = 1'b1;
        rd_we     = 1'b1;
        src_b_sel = COLD_SRCB_RS2;
        if (funct7 == 7'b0000001) begin
          is_muldiv = (MULDIV != 0);
          illegal   = (MULDIV == 0);
        end else if (funct7 == 7'b0000000) begin
          unique case (funct3)
            3'b000: alu_op = COLD_ALU_ADD;
            3'b001: alu_op = COLD_ALU_SLL;
            3'b010: alu_op = COLD_ALU_SLT;
            3'b011: alu_op = COLD_ALU_SLTU;
            3'b100: alu_op = COLD_ALU_XOR;
            3'b101: alu_op = COLD_ALU_SRL;
            3'b110: alu_op = COLD_ALU_OR;
            3'b111: alu_op = COLD_ALU_AND;
            default: illegal = 1'b1;
          endcase
        end else if (funct7 == 7'b0100000) begin
          unique case (funct3)
            3'b000:  alu_op = COLD_ALU_SUB;
            3'b101:  alu_op = COLD_ALU_SRA;
            default: illegal = 1'b1;
          endcase
        end else begin
          illegal = 1'b1;
        end
      end

      // ------------------------------------------------------------- MISC-MEM
      7'b0001111: begin
        // fence / fence.i are architectural no-ops on this in-order core
        is_fence = 1'b1;
      end

      // ------------------------------------------------------------- SYSTEM
      7'b1110011: begin
        if (funct3 == 3'b000) begin
          unique case (insn[31:20])
            12'h000: is_ecall  = 1'b1;
            12'h001: is_ebreak = 1'b1;
            12'h302: is_mret   = 1'b1;
            12'h105: ;  // wfi -- no-op, this core never sleeps
            default: illegal = 1'b1;
          endcase
          if (insn[19:7] != 13'b0) illegal = 1'b1;
        end else if (funct3 == 3'b100) begin
          illegal = 1'b1;
        end else begin
          is_csr   = 1'b1;
          uses_rs1 = ~funct3[2];
          rd_we    = 1'b1;
          wb_sel   = COLD_WB_CSR;
          imm      = {27'b0, insn[19:15]}; // zimm for CSRRxI
          unique case (funct3[1:0])
            2'b01:   csr_op = COLD_CSR_RW;
            2'b10:   csr_op = COLD_CSR_RS;
            2'b11:   csr_op = COLD_CSR_RC;
            default: illegal = 1'b1;
          endcase
        end
      end

      default: illegal = 1'b1;
    endcase

    // x0 is never a real destination
    if (rd_addr == 5'd0) rd_we = 1'b0;
  end

endmodule
