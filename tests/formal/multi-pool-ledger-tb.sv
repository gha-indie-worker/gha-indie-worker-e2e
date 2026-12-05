module multi_pool_ledger_tb;
 parameter integer MUTANT=0;
 reg clk=0,rst=0;reg [1:0] op=0,select_mask=0,amount0=0,amount1=0,generation_in=0;
 reg slot_in=0;wire accepted,slot_out;wire [1:0] generation_out,used0,used1;
 atto_multi_pool_ledger #(.W(2),.G(2),.CAP0(2'd2),.CAP1(2'd1),.MUTANT(MUTANT)) dut(.*);
 integer fd,n,rows=0;integer a,b,c,d,e,f,g,h,i,j,k;
 reg [1023:0] file_name;
 initial begin
  if(!$value$plusargs("vectors=%s",file_name))$fatal(1,"missing vectors");
  fd=$fopen(file_name,"r");if(!fd)$fatal(1,"cannot open vectors");
  while(!$feof(fd))begin
   n=$fscanf(fd,"%d %d %d %d %d %d %d %d %d %d %d\n",a,b,c,d,e,f,g,h,i,j,k);
   if(n!=11)$fatal(1,"bad vector at %0d",rows);
   rst=(a==3);op=a;select_mask=b;amount0=c;amount1=d;slot_in=e;generation_in=f;
   #1;clk=1;#1;
   if(accepted!==g[0]||slot_out!==h[0]||generation_out!==i[1:0]||used0!==j[1:0]||used1!==k[1:0])
    $fatal(1,"LEDGER_MISMATCH row=%0d op=%0d actual=%0d,%0d,%0d,%0d,%0d expected=%0d,%0d,%0d,%0d,%0d",rows,a,accepted,slot_out,generation_out,used0,used1,g,h,i,j,k);
   clk=0;#1;rows=rows+1;
  end
  $fclose(fd);if(rows!=62780)$fatal(1,"coverage mismatch");
  $display("HDL_LEDGER_PASS rows=%0d",rows);$finish;
 end
endmodule
