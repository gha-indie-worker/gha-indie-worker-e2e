using L=Ores.Net.Runtime.MultiPoolReservationLedgerV1;
internal static class LedgerValueReceipts {
    private static void Require(bool b) {if(!b)throw new InvalidOperationException("value receipt mismatch");}
    private static void RunLoop(L l,L foreign,ulong?[] request,ulong?[] denied,ulong[] snapshot,int rounds) {
        for(int i=0;i<rounds;i++){
            Require(l.TryReserveValue(request,out var r));
            Require(l.SnapshotInto(snapshot)&&snapshot[0]==ulong.MaxValue&&snapshot[1]==2);
            Require(!l.TryReserveValue(denied,out var invalid));
            Require(!l.AcknowledgeReclaimValue(invalid)&&!foreign.AcknowledgeReclaimValue(r));
            Require(l.AcknowledgeReclaimValue(r)&&!l.AcknowledgeReclaimValue(r));
            Require(l.SnapshotInto(snapshot)&&snapshot[0]==0&&snapshot[1]==0);
        }
    }
    public static void Run() {
        var l=new L(new ulong[]{ulong.MaxValue,3},2);
        var foreign=new L(new ulong[]{ulong.MaxValue,3},2);
        ulong?[] request={ulong.MaxValue,2}, denied={1,0}, zero={0,null};
        var snapshot=new ulong[2];
        Require(!l.AcknowledgeReclaimValue(default));
        Require(l.TryReserveValue(zero,out var old));
        Require(l.AcknowledgeReclaimValue(old));
        var obj=l.Reserve(zero);
        Require(obj is not null&&!l.AcknowledgeReclaimValue(old));
        Require(l.TryReserveValue(zero,out var peer));
        Require(!l.TryReserveValue(zero,out _)&&l.Reserve(zero) is null);
        Require(l.AcknowledgeReclaim(obj)&&l.AcknowledgeReclaimValue(peer));
        Require(l.TryReserveValue(zero,out var newer));
        Require(!l.AcknowledgeReclaimValue(old)&&l.AcknowledgeReclaimValue(newer));
        // Warm all measured paths. Arrays, ledger, and locks already initialized.
        RunLoop(l,foreign,request,denied,snapshot,20000);
        long before=GC.GetAllocatedBytesForCurrentThread();
        RunLoop(l,foreign,request,denied,snapshot,100000);
        long delta=GC.GetAllocatedBytesForCurrentThread()-before;
        Require(delta==0);
        for(int i=0;i<64;i++){
            Require(l.TryReserveValue(request,out var r));
            using var start=new Barrier(2);
            var a=Task.Factory.StartNew(()=>{start.SignalAndWait();return l.AcknowledgeReclaimValue(r);},CancellationToken.None,TaskCreationOptions.LongRunning,TaskScheduler.Default);
            var b=Task.Factory.StartNew(()=>{start.SignalAndWait();return l.AcknowledgeReclaimValue(r);},CancellationToken.None,TaskCreationOptions.LongRunning,TaskScheduler.Default);
            Require(Task.WaitAll(new Task[]{a,b},TimeSpan.FromSeconds(10)));
            Require(a.Result!=b.Result);
            Require(l.SnapshotInto(snapshot)&&snapshot[0]==0&&snapshot[1]==0);
        }
        Console.WriteLine($"NET_VALUE_RECEIPTS_PASS rounds=100000 allocated={delta} races=64");
    }
}
