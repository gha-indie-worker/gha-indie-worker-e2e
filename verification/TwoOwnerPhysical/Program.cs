using Ores.Net.Runtime;
using L=Ores.Net.Runtime.MultiPoolReservationLedgerV1;
using S=Ores.Net.Runtime.MultiPoolScopedAllocationV1;
internal static class Program{
    static readonly ulong[] Full=[4,3],Zero=[0,0];
    static readonly ulong?[] Request=[4,3];
    sealed class BodyFailure:Exception{}
    static void Req(bool b,string why){if(!b)throw new InvalidOperationException(why);}
    static void Balance(L l,ulong[] want){ulong[] actual=[0,0];Req(l.SnapshotInto(actual)&&actual.SequenceEqual(want),"balance");}
    static void Denied(L l){
        Balance(l,Full);Req(!l.TryReserveValue([1,null],out _),"pool0 early admission");Req(!l.TryReserveValue([null,1],out _),"pool1 early admission");
    }
    static TaskCompletionSource<bool> Signal()=>new(TaskCreationOptions.RunContinuationsAsynchronously);
    static void RegisterDenied(SelectContinuationFence f,string expected){
        try{f.Register(1);throw new Exception("unexpected registration");}
        catch(InvalidOperationException ex){Req(ex.Message==expected,"denial identity");}
    }
    static async Task Run(int first,bool early,int failure){
        var l=new L(Full,3);using var scope=S.TryOpen(l,Request)??throw new InvalidOperationException("scope");
        var f=new SelectContinuationFence(1,3);
        var tickets=new[]{f.Register(1),f.Register(1)};var queued=f.Register(1);
        var entered=new[]{Signal(),Signal()};var finish=new[]{Signal(),Signal()};
        using var cancel=new CancellationTokenSource();
        Task Worker(int i)=>Task.Run(async ()=>{
            try{
                bool ok=await f.TryInvokeAsync(tickets[i],async ()=>{
                    scope.Write(i,0,(byte)(41+i));entered[i].SetResult(true);
                    await finish[i].Task.ConfigureAwait(false);
                    Req(scope.Read(i,0)==41+i,"last backing access");
                    if(i==first&&failure==1)throw new BodyFailure();
                    if(i==first&&failure==2)cancel.Token.ThrowIfCancellationRequested();
                });
                Req(ok&&(i!=first||failure==0),"callback outcome");
            }catch(BodyFailure){Req(i==first&&failure==1,"wrong failure");}
            catch(OperationCanceledException ex){Req(i==first&&failure==2&&ex.CancellationToken==cancel.Token,"wrong cancellation");}
        });
        var workers=new[]{Worker(0),Worker(1)};
        try{
            await Task.WhenAll(entered.Select(x=>x.Task)).WaitAsync(TimeSpan.FromSeconds(5));
            Req(f.Executing==2&&f.PendingTickets==1,"two executions");
            RegisterDenied(f,"Continuation physical capacity exhausted");Req(!f.Advance(1),"rollover");
            Req(f.TryClaim(tickets[0])==null&&f.TryClaim(tickets[1])==null,"replay");Denied(l);
            if(early){Req(f.Close()&&!f.RetirementReady,"early STOP");Req(!queued.Active&&f.TryClaim(queued)==null,"queued");}
            if(failure==2)cancel.Cancel();
            finish[first].SetResult(true);await workers[first].WaitAsync(TimeSpan.FromSeconds(5));
            Req(f.Executing==1&&!f.RetirementReady,"first retirement");Denied(l);
            if(!early){Req(f.Close()&&!f.RetirementReady,"late STOP");Req(!queued.Active&&f.TryClaim(queued)==null,"queued");}
            RegisterDenied(f,"Continuation fence is closed");
            finish[1-first].SetResult(true);await workers[1-first].WaitAsync(TimeSpan.FromSeconds(5));
            Req(f.RetirementReady&&f.Executing==0&&f.PendingTickets==0,"final retirement");Denied(l);
            Req(scope.Read(0,0)==41&&scope.Read(1,0)==42,"backing retained after logical readiness");
        }finally{
            finish[0].TrySetResult(true);finish[1].TrySetResult(true);
            await Task.WhenAll(workers).WaitAsync(TimeSpan.FromSeconds(5));
        }
        scope.Dispose();Balance(l,Zero);
        try{scope.Read(0,0);throw new Exception("disposed read");}catch(ObjectDisposedException){}
        Req(l.TryReserveValue(Request,out var next)&&l.AcknowledgeReclaimValue(next),"readmission");Balance(l,Zero);
    }
    static async Task Main(){
        int cases=0;for(int n=0;n<32;n++)for(int i=0;i<2;i++)foreach(bool early in new[]{false,true})for(int mode=0;mode<3;mode++){await Run(i,early,mode);cases++;}
        Req(cases==384,"census");Console.WriteLine("NET_TWO_OWNER_PHYSICAL_PASS cases=384 exceptions=128 cancellations=128");
    }
}
