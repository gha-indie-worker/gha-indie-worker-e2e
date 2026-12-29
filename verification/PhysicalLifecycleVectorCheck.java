package dev.oreslang.runtime;
import dev.atto.runtime.memory.MultiPoolReservationLedgerV1;
import dev.atto.runtime.memory.MultiPoolScopedAllocationV1;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

/** Host-boundary trace: successful open/close attests the scoped API contract,
 * not separate observation of every FFM allocator call. Confined owner only. */
public final class PhysicalLifecycleVectorCheck {
    static final boolean[] BOTH={true,true};
    static final long[] CAP={-1L,-1L}, SMALL={4,3}, PEER={-5L,-4L};
    static final class BodyFailure extends RuntimeException {private static final long serialVersionUID=1;}
    static void req(boolean ok){if(!ok)throw new AssertionError("lifecycle mismatch");}
    static void balance(MultiPoolReservationLedgerV1 l,long[] expected){
        long[] actual=new long[2];req(l.snapshot_into(actual)&&Arrays.equals(actual,expected));
    }
    static final class Trace {
        final List<String> events=new ArrayList<>();
        void event(String op,String receipt,String extra){events.add("{\"op\":\""+op+"\",\"receipt\":\""+receipt+"\""+extra+"}");}
        void e(String op,String extra){event(op,"r",extra);}
        void e(String op){e(op,"");}
        void exec(String op,int epoch){e(op,",\"epoch\":\""+epoch+"\",\"carrier\":\"owner\"");}
        void close(String reason){e("close",",\"reason\":\""+reason+"\"");}
        void print(){System.out.println("{\"version\":2,\"capacity\":[\"18446744073709551615\",\"18446744073709551615\"],\"events\":["+String.join(",",events)+"]}");}
    }
    static void denied(MultiPoolReservationLedgerV1 l,Trace t){
        req(l.reserve(new boolean[]{true,false},new long[]{1,0})==0);
        req(l.reserve(new boolean[]{false,true},new long[]{0,1})==0);
        t.event("capacity_denied","probe",",\"charge\":[\"1\",\"0\"]");
        t.event("capacity_denied","probe",",\"charge\":[\"0\",\"1\"]");
        balance(l,CAP);
    }
    public static void main(String[] args){
        req(args.length==1);String mode=args[0];req(List.of("running","queued","handoff","exception").contains(mode));
        var l=new MultiPoolReservationLedgerV1(CAP,3);
        var t=new Trace();
        long peer=l.reserve(BOTH,PEER);req(peer!=0);
        t.event("reserve","peer",",\"actor\":\"peer\",\"generation\":\"18446744073709551615\",\"charge\":[\"18446744073709551611\",\"18446744073709551612\"]");
        var scope=MultiPoolScopedAllocationV1.try_open(l,BOTH,SMALL);req(scope!=null);
        try(scope){
            balance(l,CAP);req(scope.size(0)==4&&scope.size(1)==3);
            t.e("reserve",",\"actor\":\"a\",\"generation\":\"1\",\"charge\":[\"4\",\"3\"]");
            t.e("allocate",",\"pool\":0,\"bytes\":\"4\"");t.e("allocate",",\"pool\":1,\"bytes\":\"3\"");
            var gate=new ActorContinuationLedger(1);
            final int[] calls={0};
            var first=gate.admit(ActorContinuationLedger.Lane.ORDINARY,()->{
                calls[0]++;req(gate.snapshot().running()==1);t.exec("claim",1);
                scope.write(0,3,(byte)42);req(scope.read(0,3)==42);denied(l,t);
                if(!mode.equals("handoff")){
                    gate.sealAll();t.close(mode.equals("exception")?"panic":"stop");req(!gate.retirementReady());
                    if(mode.equals("exception"))throw new BodyFailure();
                }
            });
            req(gate.snapshot().queued()==1);t.e("publish");
            if(mode.equals("queued")){
                gate.sealAll();t.close("stop");first.run();req(calls[0]==0);
            }else{
                boolean failed=false;
                try{first.run();}catch(BodyFailure ex){failed=true;}
                req(failed==mode.equals("exception")&&calls[0]==1&&gate.snapshot().running()==0);
                if(mode.equals("handoff")){
                    t.exec("suspend",1);
                    var second=gate.admit(ActorContinuationLedger.Lane.ORDINARY,()->{
                        calls[0]++;t.exec("claim",2);req(scope.read(0,3)==42);
                        gate.sealAll();t.close("stop");req(!gate.retirementReady());denied(l,t);
                    });
                    try{first.run();throw new AssertionError("replay");}catch(IllegalStateException ex){req(ex.getMessage().contains("receipt replay"));}
                    second.run();req(calls[0]==2);t.exec("retire",2);
                }else t.exec("retire",1);
            }
            req(gate.retirementReady()&&!gate.hasReleaseFailure());denied(l,t);
            t.e("release_begin");
        }
        balance(l,PEER);
        try{scope.read(0,0);throw new AssertionError("closed scope");}catch(IllegalStateException ex){req(ex.getMessage().equals("closed"));}
        // The closed scoped API guarantees that arena close precedes its refund.
        t.e("free",",\"pool\":0,\"bytes\":\"4\"");t.e("free",",\"pool\":1,\"bytes\":\"3\"");t.e("release_end");t.e("settle");
        long probe=l.reserve(BOTH,SMALL);req(probe!=0&&l.acknowledge_reclaim(probe));balance(l,PEER);
        t.event("close","peer",",\"reason\":\"rollback\"");t.event("release_begin","peer","");
        t.event("release_end","peer","");req(l.acknowledge_reclaim(peer));t.event("settle","peer","");
        balance(l,new long[]{0,0});t.print();
    }
}
