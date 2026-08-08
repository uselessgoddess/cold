// frost_regfile -- 31x32 architectural register file with write-first
// (read-during-write) behaviour, which removes the WB->ID hazard class.
module frost_regfile (
    input  logic        clk,
    input  logic        rst_n,

    input  logic [4:0]  rs1_addr,
    output logic [31:0] rs1_data,
    input  logic [4:0]  rs2_addr,
    output logic [31:0] rs2_data,

    input  logic        we,
    input  logic [4:0]  waddr,
    input  logic [31:0] wdata
);

  logic [31:0] regs [0:31]; // regs[0] exists but is never written or read

  // synthesis: inferred as flops (a 32x32 2R1W SRAM makes no sense at this size)
  always_ff @(posedge clk or negedge rst_n) begin
    if (!rst_n) begin
      // Blocking for the same reason as frost_bpred's reset loop: a delayed
      // assignment to an array inside a loop is a portability trap, and the
      // reset branch is the one place where the distinction cannot matter.
      for (int i = 1; i < 32; i++) regs[i] = 32'b0;
    end else if (we && waddr != 5'd0) begin
      regs[waddr] <= wdata;
    end
  end

  always_comb begin
    if (rs1_addr == 5'd0)                        rs1_data = 32'b0;
    else if (we && waddr == rs1_addr)            rs1_data = wdata; // write-first
    else                                         rs1_data = regs[rs1_addr];

    if (rs2_addr == 5'd0)                        rs2_data = 32'b0;
    else if (we && waddr == rs2_addr)            rs2_data = wdata;
    else                                         rs2_data = regs[rs2_addr];
  end

endmodule
