using System;
using System.Runtime.InteropServices;
namespace Ores.Net.Runtime;

// Trusted host native backing; explicit Dispose is mandatory. No raw pointer
// or span escapes. Requested payload bytes, not RSS or allocator overhead.
public sealed unsafe class MultiPoolScopedAllocationV1 : IDisposable {
    private readonly MultiPoolReservationLedgerV1 ledger;
    private readonly nuint[] sizes;
    private readonly nint[] buffers;
    private readonly object gate = new();
    private MultiPoolReservationLedgerV1.ValueReceipt receipt;
    private bool held, released;

    private MultiPoolScopedAllocationV1(MultiPoolReservationLedgerV1 ledger, nuint[] sizes) {
        this.ledger=ledger; this.sizes=sizes; buffers=new nint[sizes.Length];
    }

    public static MultiPoolScopedAllocationV1? TryOpen(
        MultiPoolReservationLedgerV1 ledger, ReadOnlySpan<ulong?> request) => Open(ledger,request,0);

    internal static MultiPoolScopedAllocationV1? Open(
        MultiPoolReservationLedgerV1 ledger, ReadOnlySpan<ulong?> request, int fail) {
        ArgumentNullException.ThrowIfNull(ledger);
        if(request.Length<1 || request.Length>64 || fail<0) return null;
        var staged=request.ToArray();
        var sizes=new nuint[staged.Length];
        for(int p=0;p<sizes.Length;p++) {
            ulong n=staged[p].GetValueOrDefault();
            if(n>(ulong)nint.MaxValue) return null;
            sizes[p]=(nuint)n;
        }
        var scope=new MultiPoolScopedAllocationV1(ledger,sizes);
        if(!ledger.TryReserveValue(staged,out scope.receipt)) return null;
        scope.held=true;
        try {
            int ordinal=0;
            for(int p=0;p<sizes.Length;p++) {
                if(sizes[p]==0) continue;
                if(++ordinal==fail) {scope.Dispose();return null;}
                scope.buffers[p]=(nint)NativeMemory.AllocZeroed(sizes[p]);
                if(scope.buffers[p]==0) {scope.Dispose();return null;}
            }
            return scope;
        } catch {
            scope.Dispose();
            throw;
        }
    }

    private void Check(int pool,nuint offset) {
        if(released||!held) throw new ObjectDisposedException(nameof(MultiPoolScopedAllocationV1));
        if(pool<0||pool>=sizes.Length||offset>=sizes[pool]||buffers[pool]==0)
            throw new ArgumentOutOfRangeException(nameof(offset));
    }
    public byte Read(int pool,nuint offset) {
        lock(gate) {Check(pool,offset);return *((byte*)buffers[pool]+(nint)offset);}
    }
    public void Write(int pool,nuint offset,byte value) {
        lock(gate) {Check(pool,offset);*((byte*)buffers[pool]+(nint)offset)=value;}
    }
    public void Dispose() {
        lock(gate) {
            if(!released) {
                for(int p=0;p<buffers.Length;p++) {
                    if(buffers[p]==0) continue;
                    NativeMemory.Free((void*)buffers[p]);buffers[p]=0;
                }
                released=true;
            }
            if(held) {
                if(!ledger.AcknowledgeReclaimValue(receipt))
                    throw new InvalidOperationException("reclaim acknowledgement failed");
                held=false;receipt=default;
            }
        }
    }
}
