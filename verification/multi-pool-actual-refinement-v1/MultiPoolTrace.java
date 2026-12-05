import dev.atto.runtime.memory.MultiPoolReservationLedgerV1;
import java.io.*;
public class MultiPoolTrace {
 static final long[][] AMOUNTS={{0,0,0},{0,0,0},{-1L,3,0},{1,0,0},{0,3,0},{1,2,3},{0,1,5}};
 static final boolean[][] SELECT={{false,false,false},{true,false,false},{true,true,false},{true,true,true},{false,true,false},{true,true,true},{false,true,true}};
 public static void main(String[] args)throws Exception{
  var in=new BufferedReader(new InputStreamReader(System.in));var out=new BufferedWriter(new OutputStreamWriter(System.out));String row;int c=0;
  while((row=in.readLine())!=null){
   var l=new MultiPoolReservationLedgerV1(new long[]{-1L,4,5},2);
   var foreign=new MultiPoolReservationLedgerV1(new long[]{-1L,4,5},2);
   long[] handles=new long[6],used=new long[3];String[] ops=row.split(" ");
   if(ops.length>6)throw new AssertionError("history length");
   for(int j=0;j<ops.length;j++){int op=Integer.parseInt(ops[j]);boolean ok;
    if(op>=0&&op<7){handles[j]=l.reserve(SELECT[op],AMOUNTS[op]);ok=handles[j]!=0;}
    else if(op>=7&&op<13)ok=l.acknowledge_reclaim(handles[op-7]);
    else if(op>=13&&op<19)ok=foreign.acknowledge_reclaim(handles[op-13]);
    else if(op==19)ok=true;else throw new AssertionError("opcode");
    if(!l.snapshot_into(used))throw new AssertionError("snapshot");
    out.write(c+":"+j+":"+op+":"+(ok?1:0)+":"+Long.toUnsignedString(used[0])+":"+Long.toUnsignedString(used[1])+":"+Long.toUnsignedString(used[2])+"\n");
   }c++;
  }out.flush();
 }
}
