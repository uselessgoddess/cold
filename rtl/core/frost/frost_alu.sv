// frost_alu -- the boring 32-bit ALU. Swap this module out first when you want
// to play with adder/shifter structures: it is the classic critical path.
`include "cold_defs.svh"

module frost_alu (
    input  logic [3:0]  op,
    input  logic [31:0] a,
    input  logic [31:0] b,
    output logic [31:0] y
);

  logic signed [31:0] as;
  logic        [4:0]  shamt;

  assign as    = $signed(a);
  assign shamt = b[4:0];

  always_comb begin
    unique case (op)
      COLD_ALU_ADD:  y = a + b;
      COLD_ALU_SUB:  y = a - b;
      COLD_ALU_SLL:  y = a << shamt;
      COLD_ALU_SLT:  y = {31'b0, (as < $signed(b))};
      COLD_ALU_SLTU: y = {31'b0, (a < b)};
      COLD_ALU_XOR:  y = a ^ b;
      COLD_ALU_SRL:  y = a >> shamt;
      COLD_ALU_SRA:  y = $unsigned(as >>> shamt);
      COLD_ALU_OR:   y = a | b;
      COLD_ALU_AND:  y = a & b;
      COLD_ALU_B:    y = b;
      default:       y = 32'b0;
    endcase
  end

endmodule
