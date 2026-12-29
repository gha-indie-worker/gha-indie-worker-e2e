package dev.oreslang.runtime;
import dev.atto.runtime.memory.MultiPoolReservationLedgerV1;
import dev.atto.runtime.memory.MultiPoolScopedAllocationV1;
import java.util.Arrays;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicReference;

/** Host integration: the admitted callback and terminal resource close share the confined FFM owner. */
public final class NativeContinuationRetirementCheck {
    static final long[] FULL={4,3}, ZERO={0,0};
    static final boolean[] BOTH={true,true};
    static final class BodyFailure extends RuntimeException {private static final long serialVersionUID=1;}
    static final class ReleaseFailure extends RuntimeException {private static final long serialVersionUID=1;}
    static void require(boolean b,String why){if(!b)throw new AssertionError(why);}
    static void await(CountDownLatch l){
        try{require(l.await(5,TimeUnit.SECONDS),"barrier timeout");}
        catch(InterruptedException ex){Thread.currentThread().interrupt();throw new AssertionError(ex);}
    }
    static void balance(MultiPoolReservationLedgerV1 pool,long[] want){
        long[] got=new long[2];require(pool.snapshot_into(got)&&Arrays.equals(got,want),"ledger balance");
    }
    static void denied(MultiPoolReservationLedgerV1 pool){
        require(pool.reserve(new boolean[]{true,false},new long[]{1,0})==0,"pool 0 premature admission");
        require(pool.reserve(new boolean[]{false,true},new long[]{0,1})==0,"pool 1 premature admission");
        balance(pool,FULL);
    }
    static void run(boolean bodyFailure,boolean releaseFailure) throws InterruptedException {
        var pool=new MultiPoolReservationLedgerV1(FULL,2);
        var gate=new ActorContinuationLedger(1);
        var entered=new CountDownLatch(1);var finishBody=new CountDownLatch(1);
        var releasing=new CountDownLatch(1);var finishRelease=new CountDownLatch(1);
        var observed=new CountDownLatch(1);var finishQuarantine=new CountDownLatch(1);
        var failure=new AtomicReference<Throwable>();
        var infrastructure=new AtomicReference<Throwable>();
        var receipt=new AtomicReference<ActorContinuationLedger.Admission>();
        var backing=new AtomicReference<MultiPoolScopedAllocationV1>();
        Thread worker=new Thread(()->{
            try{
                var scope=MultiPoolScopedAllocationV1.try_open(pool,BOTH,FULL);
                require(scope!=null,"scope admission");backing.set(scope);
                try(scope){
                    var r=gate.admit(ActorContinuationLedger.Lane.ORDINARY,()->{
                        scope.write(0,3,(byte)42);entered.countDown();await(finishBody);
                        require(scope.read(0,3)==42,"last access");
                        if(bodyFailure)throw new BodyFailure();
                    },()->{
                        releasing.countDown();await(finishRelease);
                        require(scope.read(0,3)==42,"live backing during terminal release");
                        if(releaseFailure)throw new ReleaseFailure();
                        scope.close();
                    });
                    receipt.set(r);
                    try{r.run();}catch(BodyFailure|ReleaseFailure ex){failure.set(ex);}
                    observed.countDown();await(finishQuarantine);
                }
                // The explicit owner cleanup in the failure test is external recovery,
                // not permission to clear the continuation ledger's quarantined debt.
            }catch(Throwable ex){infrastructure.set(ex);}
        });
        worker.setDaemon(true);worker.start();
        try{
            await(entered);denied(pool);
            try{backing.get().close();throw new AssertionError("foreign close accepted");}
            catch(IllegalStateException ex){require("foreign thread".equals(ex.getMessage()),"foreign close diagnostic");}
            gate.sealAll();receipt.get().close();require(!gate.retirementReady(),"retired while callback live");
            require(gate.snapshot().running()==1,"execution charge");denied(pool);
            finishBody.countDown();await(releasing);
            receipt.get().close();require(!gate.retirementReady(),"retired while release live");
            require(gate.snapshot().running()==1,"release charge");denied(pool);
            finishRelease.countDown();await(observed);
            Throwable ex=failure.get();
            if(bodyFailure){
                require(ex instanceof BodyFailure,"body failure identity");
                require(ex.getSuppressed().length==(releaseFailure?1:0),"suppressed count");
                if(releaseFailure)require(ex.getSuppressed()[0] instanceof ReleaseFailure,"release failure identity");
            }else require(releaseFailure?ex instanceof ReleaseFailure:ex==null,"release outcome");
            require(gate.hasReleaseFailure()==releaseFailure,"quarantine status");
            require(gate.retirementReady()!=releaseFailure,"retirement status");
            if(releaseFailure)denied(pool);else balance(pool,ZERO);
        }finally{
            finishBody.countDown();finishRelease.countDown();finishQuarantine.countDown();worker.join(5000);
        }
        require(!worker.isAlive()&&infrastructure.get()==null,"worker failed or stranded");
        balance(pool,ZERO);
        require(gate.retirementReady()!=releaseFailure,"quarantine must not be inferred clear");
        long next=pool.reserve(BOTH,FULL);require(next!=0&&pool.acknowledge_reclaim(next),"readmission");
        balance(pool,ZERO);
    }
    public static void main(String[] args) throws Exception{
        int cases=0;
        for(int i=0;i<32;i++)for(int b=0;b<2;b++)for(int r=0;r<2;r++){
            run(b!=0,r!=0);cases++;
        }
        require(cases==128,"case census");
        System.out.println("JAVA_NATIVE_CONTINUATION_RETIREMENT_PASS cases=128 quarantine=64");
    }
}
