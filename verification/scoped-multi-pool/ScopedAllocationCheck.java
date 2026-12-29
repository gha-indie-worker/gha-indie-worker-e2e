package dev.atto.runtime.memory;

import java.util.Arrays;
import java.util.concurrent.atomic.AtomicBoolean;
import static dev.atto.runtime.memory.MultiPoolScopedAllocationV1.try_open;

public final class ScopedAllocationCheck {
    private static void req(boolean b) { if (!b) throw new AssertionError("mismatch"); }
    private static void balance(MultiPoolReservationLedgerV1 l, long... expected) {
        long[] got=new long[expected.length]; req(l.snapshot_into(got)&&Arrays.equals(got,expected));
    }
    private static void expect_closed(MultiPoolScopedAllocationV1 s) {
        try { s.read(0,0); throw new AssertionError("closed access"); } catch(IllegalStateException expected) {}
    }
    public static void main(String[] args) throws Exception {
        int cases=0, accepted=0, rollback=0;
        for(int mask=1;mask<8;mask++) for(int a=1;a<=3;a++) for(int b=1;b<=3;b++)
        for(int c=1;c<=3;c++) for(int fail=0;fail<=3;fail++) {
            var l=new MultiPoolReservationLedgerV1(new long[]{4,4,4},2);
            long peer=l.reserve(new boolean[]{true,true,true},new long[]{1,1,1});req(peer!=0);
            boolean[] selected={ (mask&1)!=0,(mask&2)!=0,(mask&4)!=0 };
            long[] sizes={a,b,c};
            boolean ok=fail==0||fail>Integer.bitCount(mask);
            var s=MultiPoolScopedAllocationV1.open(l,selected,sizes,fail);
            req((s!=null)==ok);
            if(ok) {
                balance(l,1+(selected[0]?a:0),1+(selected[1]?b:0),1+(selected[2]?c:0));
                try(s) {
                    for(int p=0;p<3;p++) if(selected[p]) {
                        req(s.size(p)==sizes[p]&&s.read(p,0)==0);
                        s.write(p,sizes[p]-1,(byte)42);req(s.read(p,sizes[p]-1)==42);
                        try { s.read(p,sizes[p]); throw new AssertionError("extent"); } catch(IndexOutOfBoundsException expected) {}
                    }
                }
                s.close();expect_closed(s);accepted++;
            } else rollback++;
            balance(l,1,1,1);req(l.acknowledge_reclaim(peer));balance(l,0,0,0);cases++;
        }
        var l=new MultiPoolReservationLedgerV1(new long[]{8,8},1);
        req(try_open(l,new boolean[]{false,false},new long[]{0,0})==null);
        req(try_open(l,new boolean[]{true,false},new long[]{-1,0})==null);
        req(try_open(l,new boolean[]{true,false},new long[]{9,0})==null);
        try(var zero=try_open(l,new boolean[]{true,false},new long[]{0,0})) {
            req(zero!=null);req(try_open(l,new boolean[]{true,false},new long[]{1,0})==null);
        }
        var s=try_open(l,new boolean[]{true,true},new long[]{8,8});req(s!=null);
        AtomicBoolean denied=new AtomicBoolean();
        Thread t=new Thread(()->{try{s.close();}catch(IllegalStateException expected){denied.set(true);}});
        t.start();t.join();req(denied.get());balance(l,8,8);
        try(s) { throw new IllegalArgumentException("body"); } catch(IllegalArgumentException expected) {}
        balance(l,0,0);expect_closed(s);
        req(cases==756&&accepted==432&&rollback==324);
        System.out.printf("JAVA_SCOPED_ALLOC_PASS cases=%d success=%d rollback=%d%n",cases,accepted,rollback);
    }
}
