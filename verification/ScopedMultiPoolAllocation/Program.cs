using Ores.Net.Runtime;
using L=Ores.Net.Runtime.MultiPoolReservationLedgerV1;
using S=Ores.Net.Runtime.MultiPoolScopedAllocationV1;
static void Req(bool b){if(!b)throw new InvalidOperationException("mismatch");}
static void Balance(L l,params ulong[] expected){var got=new ulong[expected.Length];Req(l.SnapshotInto(got)&&got.SequenceEqual(expected));}
static void Closed(S s){try{s.Read(0,0);throw new InvalidOperationException("closed access");}catch(ObjectDisposedException){}}
int cases=0,accepted=0,rollback=0;
for(int mask=1;mask<8;mask++)for(int a=1;a<=3;a++)for(int b=1;b<=3;b++)for(int c=1;c<=3;c++)for(int fail=0;fail<=3;fail++){
    var l=new L(new ulong[]{4,4,4},2);
    Req(l.TryReserveValue(new ulong?[]{1,1,1},out var peer));
    ulong?[] request={(mask&1)!=0?(ulong)a:null,(mask&2)!=0?(ulong)b:null,(mask&4)!=0?(ulong)c:null};
    bool ok=fail==0||fail>System.Numerics.BitOperations.PopCount((uint)mask);
    var scope=S.Open(l,request,fail);
    Req((scope is not null)==ok);
    if(scope is not null){
        Balance(l,request.Select(x=>x.GetValueOrDefault()+1).ToArray());
        using(scope){
            for(int p=0;p<3;p++)if(request[p] is ulong n){
                Req(scope.Read(p,0)==0);
                scope.Write(p,(nuint)(n-1),42);Req(scope.Read(p,(nuint)(n-1))==42);
                try{scope.Read(p,(nuint)n);throw new InvalidOperationException("extent");}catch(ArgumentOutOfRangeException){}
            }
        }
        scope.Dispose();Closed(scope);accepted++;
    }else rollback++;
    Balance(l,1,1,1);Req(l.AcknowledgeReclaimValue(peer));Balance(l,0,0,0);cases++;
}
var ledger=new L(new ulong[]{8,8},1);
Req(S.TryOpen(ledger,new ulong?[]{null,null}) is null);
Req(S.TryOpen(ledger,new ulong?[]{ulong.MaxValue,null}) is null);
Req(S.TryOpen(ledger,new ulong?[]{9,null}) is null);
using(var zero=S.TryOpen(ledger,new ulong?[]{0,null})){Req(zero is not null);Req(S.TryOpen(ledger,new ulong?[]{1,null}) is null);}
var s=S.TryOpen(ledger,new ulong?[]{8,8})??throw new InvalidOperationException("denied");
Balance(ledger,8,8);
try{using(s){throw new ArgumentException("body");}}catch(ArgumentException){}
Balance(ledger,0,0);Closed(s);
for(int i=0;i<64;i++){
    var concurrent=S.TryOpen(ledger,new ulong?[]{8,8})??throw new InvalidOperationException("denied");
    Parallel.Invoke(concurrent.Dispose,concurrent.Dispose);
    Balance(ledger,0,0);Closed(concurrent);
}
Req(cases==756&&accepted==432&&rollback==324);
Console.WriteLine($"NET_SCOPED_ALLOC_PASS cases={cases} success={accepted} rollback={rollback} dispose_races=64");
