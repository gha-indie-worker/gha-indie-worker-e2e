import dev.atto.runtime.memory.MultiPoolReservationLedgerV1;
import java.lang.management.ManagementFactory;
import java.util.Arrays;
import java.util.concurrent.CyclicBarrier;
import java.util.concurrent.atomic.AtomicReference;

public final class MultiPoolReservationLedgerCheck {
    static void check(boolean v) { if (!v) throw new AssertionError(); }
    static void counts(MultiPoolReservationLedgerV1 l, long... expected) {
        long[] actual = new long[expected.length];
        check(l.snapshot_into(actual) && Arrays.equals(actual, expected));
    }
    static void barrier(CyclicBarrier b) {
        try { b.await(); } catch (Exception e) { throw new AssertionError(e); }
    }
    public static void main(String[] args) throws Exception {
        var l = new MultiPoolReservationLedgerV1(new long[]{-1L, 4, 5}, 2);
        var f = new MultiPoolReservationLedgerV1(new long[]{-1L, 4, 5}, 2);
        boolean[] a = {true,true,false}, b = {false,true,true}, all = {true,true,true};
        check(l.reserve(new boolean[3], new long[3]) == 0);
        long x = l.reserve(a, new long[]{-1L,3,0});
        check(x != 0); counts(l, -1L,3,0);
        check(l.reserve(all,new long[]{0,2,3}) == 0);
        check(l.reserve(all,new long[]{1,0,0}) == 0); counts(l,-1L,3,0);
        long y = l.reserve(b,new long[]{0,1,5}); check(y != 0);
        check(l.reserve(all,new long[3]) == 0);
        check(!f.acknowledge_reclaim(x)); check(l.acknowledge_reclaim(x));
        long z = l.reserve(all,new long[3]); check(z != 0 && z != x);
        check(!l.acknowledge_reclaim(x)); counts(l,0,1,5);
        check(l.acknowledge_reclaim(y) && l.acknowledge_reclaim(z)); counts(l,0,0,0);
        for (int i=0;i<128;i++) {
            var shared = new MultiPoolReservationLedgerV1(new long[]{2,2,2},2);
            var gate = new CyclicBarrier(3);
            long[] results = new long[2];
            var error = new AtomicReference<Throwable>();
            Thread t1 = new Thread(() -> { try { barrier(gate); results[0]=shared.reserve(a,new long[]{2,1,0}); barrier(gate); } catch(Throwable e) {error.set(e);} });
            Thread t2 = new Thread(() -> { try { barrier(gate); results[1]=shared.reserve(new boolean[]{true,false,true},new long[]{1,0,2}); barrier(gate); } catch(Throwable e) {error.set(e);} });
            t1.start(); t2.start(); barrier(gate); barrier(gate); t1.join(); t2.join();
            check(error.get()==null && ((results[0]!=0) != (results[1]!=0)));
            if (results[0]!=0) { counts(shared,2,1,0); check(shared.acknowledge_reclaim(results[0])); }
            else { counts(shared,1,0,2); check(shared.acknowledge_reclaim(results[1])); }
            counts(shared,0,0,0);
        }
        // Thread allocation accounting measures the calling thread, not VM-wide GC.
        long[] amount = {1,1,1}, out = new long[3];
        for(int i=0;i<200_000;i++) { long t=l.reserve(all,amount); check(t!=0 && l.snapshot_into(out) && l.acknowledge_reclaim(t)); }
        var bean=(com.sun.management.ThreadMXBean)ManagementFactory.getThreadMXBean();
        check(bean.isThreadAllocatedMemorySupported()); bean.setThreadAllocatedMemoryEnabled(true);
        long id=Thread.currentThread().threadId();
        long before=bean.getThreadAllocatedBytes(id);
        for(int i=0;i<100_000;i++) { long t=l.reserve(all,amount); check(t!=0 && l.snapshot_into(out) && l.acknowledge_reclaim(t)); }
        long delta=bean.getThreadAllocatedBytes(id)-before;
        check(delta==0);
        System.out.println("JAVA_MULTI_POOL_PASS 128 concurrent rounds 100000 zero-thread-allocation operations");
    }
}
