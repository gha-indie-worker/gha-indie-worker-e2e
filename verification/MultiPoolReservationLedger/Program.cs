using Ores.Net.Runtime;
using L=Ores.Net.Runtime.MultiPoolReservationLedgerV1;
using Receipt=Ores.Net.Runtime.MultiPoolReservationLedgerV1.Receipt;
using System.Globalization;
CultureInfo.CurrentCulture=CultureInfo.InvariantCulture;
if (args.Length == 1 && args[0] == "--two-slots") { LedgerTwoSlots.Run(); return; }
if (args.Length == 1 && args[0] == "--value-receipts") { LedgerValueReceipts.Run(); return; }
if (args.Length != 0) throw new ArgumentException("unknown arguments");
static void Require(bool ok) {if(!ok)throw new InvalidOperationException("ledger mismatch");}
static ulong[] Snapshot(L l){var a=new ulong[3];Require(l.SnapshotInto(a));return a;}
static void Races(){
    for(int i=0;i<64;i++){
        var l=new L(new ulong[]{2,2,2},2);
        using var gate=new Barrier(2);
        var a=Task.Factory.StartNew(()=>{gate.SignalAndWait();return l.Reserve(new ulong?[]{2,1,null});},CancellationToken.None,TaskCreationOptions.LongRunning,TaskScheduler.Default);
        var b=Task.Factory.StartNew(()=>{gate.SignalAndWait();return l.Reserve(new ulong?[]{1,null,2});},CancellationToken.None,TaskCreationOptions.LongRunning,TaskScheduler.Default);
        Require(Task.WaitAll(new Task[]{a,b},TimeSpan.FromSeconds(10)));
        Require((a.Result is null)!=(b.Result is null));
        Require(Snapshot(l).SequenceEqual(a.Result is null?new ulong[]{1,0,2}:new ulong[]{2,1,0}));
        var r=a.Result??b.Result;
        var x=Task.Factory.StartNew(()=>{gate.SignalAndWait();return l.AcknowledgeReclaim(r);},CancellationToken.None,TaskCreationOptions.LongRunning,TaskScheduler.Default);
        var y=Task.Factory.StartNew(()=>{gate.SignalAndWait();return l.AcknowledgeReclaim(r);},CancellationToken.None,TaskCreationOptions.LongRunning,TaskScheduler.Default);
        Require(Task.WaitAll(new Task[]{x,y},TimeSpan.FromSeconds(10)));
        Require(x.Result!=y.Result&&Snapshot(l).SequenceEqual(new ulong[3]));
    }
    var cap=new ulong[]{ulong.MaxValue,4,5};var q=new L(cap,2);cap[0]=0;
    var receipt=q.Reserve(new ulong?[]{ulong.MaxValue,0,null});Require(receipt is not null);
    Require(!q.SnapshotInto(new ulong[2])&&q.Reserve(new ulong?[]{1}) is null);
    Require(q.Reserve(new ulong?[]{1,0,0}) is null&&q.Reserve(new ulong?[]{null,null,null}) is null);
    Require(Snapshot(q).SequenceEqual(new ulong[]{ulong.MaxValue,0,0}));
    Require(q.AcknowledgeReclaim(receipt)&&!q.AcknowledgeReclaim(receipt));
    foreach(var dimensions in new[]{(0,1),(65,1),(64,65536),(1,0)}){
        try{_ = new L(new ulong[dimensions.Item1],dimensions.Item2);throw new InvalidOperationException("invalid dimensions accepted");}catch(ArgumentOutOfRangeException){}
    }
    Console.Error.WriteLine("MULTIPOOL_NET_CONTROLS_PASS races=64");
}
ulong?[][] requests={new ulong?[]{null,null,null},new ulong?[]{0,null,null},new ulong?[]{ulong.MaxValue,3,null},new ulong?[]{1,0,0},new ulong?[]{null,3,null},new ulong?[]{1,2,3},new ulong?[]{null,1,5}};
string? line;int c=0,steps=0;
while((line=Console.ReadLine()) is not null){
    var l=new L(new ulong[]{ulong.MaxValue,4,5},2);var foreign=new L(new ulong[]{ulong.MaxValue,4,5},2);
    var handles=new Receipt?[6];var ops=line.Split(' ');Require(ops.Length<=6);
    for(int j=0;j<ops.Length;j++){
        int op=int.Parse(ops[j]);bool ok;
        if(op>=0&&op<7){handles[j]=l.Reserve(requests[op]);ok=handles[j] is not null;}
        else if(op>=7&&op<13)ok=l.AcknowledgeReclaim(handles[op-7]);
        else if(op>=13&&op<19)ok=foreign.AcknowledgeReclaim(handles[op-13]);
        else if(op==19)ok=true;else throw new InvalidOperationException("opcode");
        var u=Snapshot(l);Require(Snapshot(foreign).SequenceEqual(new ulong[3]));
        Console.WriteLine($"{c}:{j}:{op}:{(ok?1:0)}:{u[0]}:{u[1]}:{u[2]}");steps++;
    }c++;
}
Require(c==164100&&steps==664600);Races();
