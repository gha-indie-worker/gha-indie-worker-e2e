// Experimental two-pool, two-slot single-clock ledger. Reset is initialization
// only: system must drain or independently invalidate receipts before reset.
// Trusted command bus; no guest identity, physical-free, or allocator claim.
module atto_multi_pool_ledger #(
 parameter integer W=64, G=64,
 parameter [W-1:0] CAP0={W{1'b1}}, CAP1={W{1'b1}},
 parameter integer MUTANT=0
)(
 input wire clk,rst,
 input wire [1:0] op,select_mask,
 input wire [W-1:0] amount0,amount1,
 input wire slot_in,
 input wire [G-1:0] generation_in,
 output reg accepted,slot_out,
 output reg [G-1:0] generation_out,
 output reg [W-1:0] used0,used1
);
 localparam [G-1:0] RETIRED={G{1'b1}};
 reg [1:0] active;
 reg [G-1:0] generation[0:1];
 reg [W-1:0] charge0[0:1],charge1[0:1];
 wire [W-1:0] a=select_mask[0]?amount0:{W{1'b0}};
 wire [W-1:0] b=select_mask[1]?amount1:{W{1'b0}};
 wire avail0=!active[0]&&(generation[0]!=RETIRED||MUTANT==3);
 wire avail1=!active[1]&&(generation[1]!=RETIRED||MUTANT==3);
 wire chosen=!avail0;
 integer i;
 always @(posedge clk) begin
  accepted<=0;slot_out<=0;generation_out<=0;
  if(rst)begin
   active<=0;used0<=0;used1<=0;
   for(i=0;i<2;i=i+1)begin generation[i]<=1;charge0[i]<=0;charge1[i]<=0;end
  end else if(op==1)begin
   if(select_mask!=0&&(avail0||avail1)&&a<=CAP0-used0&&(b<=CAP1-used1||MUTANT==1))begin
    active[chosen]<=1;charge0[chosen]<=a;charge1[chosen]<=b;
    used0<=used0+a;used1<=used1+b;
    accepted<=1;slot_out<=chosen;generation_out<=generation[chosen];
   end
  end else if(op==2)begin
   if(active[slot_in]&&(generation[slot_in]==generation_in||MUTANT==2))begin
    used0<=used0-charge0[slot_in];used1<=used1-charge1[slot_in];
    charge0[slot_in]<=0;charge1[slot_in]<=0;active[slot_in]<=0;
    generation[slot_in]<=generation[slot_in]+1'b1;accepted<=1;
   end
  end
 end
endmodule
