using Ores.Net.Runtime;
using L=Ores.Net.Runtime.MultiPoolReservationLedgerV1;
using S=Ores.Net.Runtime.MultiPoolScopedAllocationV1;
// Host-boundary trace, not individual allocator callback observation.
internal static class Program{
    static readonly ulong[] Cap=[ulong.MaxValue,ulong.MaxValue],Peer=[ulong.MaxValue-4,ulong.MaxValue-3];
    static readonly ulong?[] Small=[4,3];
    sealed class BodyFailure:Exception{}
    static void Req(bool b){if(!b)throw new InvalidOperationException("lifecycle mismatch");}
    static void Balance(L l,ulong[] expected){ulong[] actual=[0,0];Req(l.SnapshotInto(actual)&&actual.SequenceEqual(expected));}
    sealed class Trace{
        readonly List<string> events=new();
        public void Event(string op,string receipt,string extra="")=>events.Add("{\"op\":\""+op+"\",\"receipt\":\""+receipt+"\""+extra+"}");
        public void E(string op,string extra="")=>Event(op,"r",extra);
        public void Exec(string op,int epoch)=>E(op,",\"epoch\":\""+epoch+"\",\"carrier\":\"owner\"");
        public void Close(string reason)=>E("close",",\"reason\":\""+reason+"\"");
        public void Print()=>Console.WriteLine("{\"version\":2,\"capacity\":[\"18446744073709551615\",\"18446744073709551615\"],\"events\":["+string.Join(",",events)+"]}");
    }
    static void Denied(L l,Trace t){
        Req(!l.TryReserveValue([1,null],out _)&&!l.TryReserveValue([null,1],out _));
        t.Event("capacity_denied","probe",",\"charge\":[\"1\",\"0\"]");t.Event("capacity_denied","probe",",\"charge\":[\"0\",\"1\"]");Balance(l,Cap);
    }
    static void Main(string[] args){
        Req(args.Length==1);string mode=args[0];Req(mode is "running" or "queued" or "handoff" or "exception" or "fail1" or "fail2");
        var l=new L(Cap,3);var t=new Trace();
        Req(l.TryReserveValue([Peer[0],Peer[1]],out var peer));
        t.Event("reserve","peer",",\"actor\":\"peer\",\"generation\":\"18446744073709551615\",\"charge\":[\"18446744073709551611\",\"18446744073709551612\"]");
        if(mode is "fail1" or "fail2"){
            Req(S.Open(l,Small,mode=="fail1"?1:2) is null);Balance(l,Peer);
            Req(l.TryReserveValue(Small,out var probe)&&l.AcknowledgeReclaimValue(probe));
            Req(l.AcknowledgeReclaimValue(peer));Balance(l,[0,0]);
            Console.WriteLine("NET_ROLLBACK_BOUNDARY_PASS");return;
        }
        var scope=S.TryOpen(l,Small)??throw new InvalidOperationException("scope denied");
        using(scope){
            Balance(l,Cap);Req(scope.Read(0,3)==0&&scope.Read(1,2)==0);
            t.E("reserve",",\"actor\":\"a\",\"generation\":\"1\",\"charge\":[\"4\",\"3\"]");
            t.E("allocate",",\"pool\":0,\"bytes\":\"4\"");t.E("allocate",",\"pool\":1,\"bytes\":\"3\"");
            var fence=new SelectContinuationFence(1,1);var first=fence.Register(1);Req(first.Active);t.E("publish");
            if(mode=="queued"){Req(fence.Close()&&fence.TryClaim(first)==null&&fence.RetirementReady);t.Close("stop");}
            else{
                var lease=fence.TryClaim(first)??throw new InvalidOperationException("claim");
                t.Exec("claim",1);scope.Write(0,3,42);Req(scope.Read(0,3)==42);Denied(l,t);
                if(mode=="handoff"){
                    Req(lease.Close()&&!lease.Close());t.Exec("suspend",1);
                    var second=fence.Register(1);Req(fence.TryClaim(first)==null);
                    lease=fence.TryClaim(second)??throw new InvalidOperationException("handoff");
                    t.Exec("claim",2);Req(scope.Read(0,3)==42);
                }
                Req(fence.Close()&&!fence.RetirementReady);t.Close(mode=="exception"?"panic":"stop");
                if(mode=="exception"){
                    try{using(lease){Denied(l,t);throw new BodyFailure();}}catch(BodyFailure){}
                    Req(!lease.Active);
                }else{Req(lease.Close()&&!lease.Close());}
                t.Exec("retire",mode=="handoff"?2:1);
            }
            Req(fence.RetirementReady);Denied(l,t);t.E("release_begin");
        }
        Balance(l,Peer);
        try{scope.Read(0,0);throw new InvalidOperationException("closed scope");}catch(ObjectDisposedException){}
        t.E("free",",\"pool\":0,\"bytes\":\"4\"");t.E("free",",\"pool\":1,\"bytes\":\"3\"");t.E("release_end");t.E("settle");
        Req(l.TryReserveValue(Small,out var admitted)&&l.AcknowledgeReclaimValue(admitted));Balance(l,Peer);
        t.Event("close","peer",",\"reason\":\"rollback\"");t.Event("release_begin","peer","");t.Event("release_end","peer","");
        Req(l.AcknowledgeReclaimValue(peer));t.Event("settle","peer","");Balance(l,[0,0]);t.Print();
    }
}
