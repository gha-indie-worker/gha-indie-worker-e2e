using Ores.Net.Runtime;
using L=Ores.Net.Runtime.MultiPoolReservationLedgerV1;
using S=Ores.Net.Runtime.MultiPoolScopedAllocationV1;
internal static class Program{
    static readonly ulong[] Full=[4,3],Zero=[0,0];
    static readonly ulong?[] Request=[4,3];
    sealed class BodyFailure:Exception{}
    static void Req(bool b,string why){if(!b)throw new InvalidOperationException(why);}
    static void Balance(L l,ulong[] want){ulong[] got=[0,0];Req(l.SnapshotInto(got)&&got.SequenceEqual(want),"balance");}
    static void Denied(L l){
        Req(!l.TryReserveValue([1,null],out _),"pool0 early admission");
        Req(!l.TryReserveValue([null,1],out _),"pool1 early admission");Balance(l,Full);
    }
    static TaskCompletionSource<bool> Signal()=>new(TaskCreationOptions.RunContinuationsAsynchronously);
    static async Task Run(int mode){
        var l=new L(Full,2);using var scope=S.TryOpen(l,Request)??throw new InvalidOperationException("scope");
        var fence=new SelectContinuationFence(1,1);var ticket=fence.Register(1);
        var entered=Signal();var finish=Signal();var retired=Signal();var release=Signal();
        using var cts=new CancellationTokenSource();
        var worker=Task.Run(async ()=>{
            try{
                bool ok=await fence.TryInvokeAsync(ticket,async ()=>{
                    scope.Write(0,3,42);entered.SetResult(true);
                    await finish.Task.ConfigureAwait(false);
                    Req(scope.Read(0,3)==42,"last native access");
                    if(mode==1)throw new BodyFailure();
                    if(mode==2)cts.Token.ThrowIfCancellationRequested();
                });
                Req(ok&&mode==0,"unexpected callback completion");
            }catch(BodyFailure){Req(mode==1,"unexpected body failure");}
            catch(OperationCanceledException ex){Req(mode==2&&ex.CancellationToken==cts.Token,"unexpected cancellation");}
            Req(fence.RetirementReady,"lease not retired after callback");retired.SetResult(true);
            await release.Task.ConfigureAwait(false);
            scope.Dispose();
        });
        try{
            await entered.Task.WaitAsync(TimeSpan.FromSeconds(5));Denied(l);
            Req(fence.Close()&&!fence.RetirementReady,"retired while callback live");
            Req(fence.TryClaim(ticket)==null&&fence.Executing==1,"post STOP execution");Denied(l);
            if(mode==2)cts.Cancel();
            finish.SetResult(true);
            await retired.Task.WaitAsync(TimeSpan.FromSeconds(5));
            Req(fence.Executing==0&&fence.RetirementReady,"logical retirement");
            Denied(l); // Logical readiness cannot refund a still-owned physical scope.
            Req(scope.Read(0,3)==42,"backing already destroyed");
        }finally{
            finish.TrySetResult(true);release.TrySetResult(true);
            await worker.WaitAsync(TimeSpan.FromSeconds(5));
        }
        Balance(l,Zero);
        try{scope.Read(0,0);throw new InvalidOperationException("closed read");}catch(ObjectDisposedException){}
        Req(l.TryReserveValue(Request,out var next)&&l.AcknowledgeReclaimValue(next),"readmission");Balance(l,Zero);
    }
    static async Task Main(){
        int cases=0;for(int i=0;i<32;i++)for(int mode=0;mode<3;mode++){await Run(mode);cases++;}
        Req(cases==96,"case census");
        Console.WriteLine("NET_NATIVE_CONTINUATION_RETIREMENT_PASS cases=96 cancellation=32 exception=32");
    }
}
