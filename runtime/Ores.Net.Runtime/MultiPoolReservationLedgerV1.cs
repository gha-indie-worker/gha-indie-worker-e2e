namespace Ores.Net.Runtime;

// Trusted host accounting primitive, not guest authority or physical-free evidence.
// Callers keep request/output spans stable while a call is in progress.
public sealed class MultiPoolReservationLedgerV1 {
    public sealed class Receipt { internal Receipt() {} }
    // Value receipts are copyable but settle at most once; the issuing object,
    // slot and nonwrapping generation jointly identify the live reservation.
    public readonly struct ValueReceipt {
        internal readonly MultiPoolReservationLedgerV1? Issuer;
        internal readonly int Slot;
        internal readonly ulong Generation;
        internal ValueReceipt(MultiPoolReservationLedgerV1 issuer, int slot, ulong generation) {
            Issuer=issuer; Slot=slot; Generation=generation;
        }
    }
    private readonly object gate = new();
    private readonly ulong[] caps, used, scratch, generations, charges;
    private readonly Receipt?[] receipts;
    private readonly bool[] valueActive;
    public MultiPoolReservationLedgerV1(ReadOnlySpan<ulong> capacities, int slots) {
        if (capacities.Length < 1 || capacities.Length > 64 ||
            slots < 1 || slots > 65536 || (long)slots * capacities.Length > 1048576)
            throw new ArgumentOutOfRangeException(nameof(slots), "ledger dimensions");
        caps = capacities.ToArray();
        used = new ulong[caps.Length]; scratch = new ulong[caps.Length];
        receipts = new Receipt?[slots]; valueActive = new bool[slots]; generations = new ulong[slots];
        charges = new ulong[slots * caps.Length]; Array.Fill(generations, 1UL);
    }
    // Gate held by all callers. No allocation/debit on rejected requests.
    private int Prepare(ReadOnlySpan<ulong?> request) {
        if (request.Length != caps.Length) return -1;
        bool any=false;
        for (int p=0; p<caps.Length; p++) {
            ulong? item=request[p]; any |= item.HasValue;
            ulong charge=item.GetValueOrDefault(); scratch[p]=charge;
            if (charge > caps[p]-used[p]) return -1;
        }
        if (!any) return -1;
        for (int s=0; s<receipts.Length; s++)
            if (receipts[s] is null && !valueActive[s] && generations[s]!=ulong.MaxValue) return s;
        return -1;
    }
    private void Debit(int s) {
        for (int p=0; p<caps.Length; p++) {
            charges[s*caps.Length+p]=scratch[p]; used[p]+=scratch[p];
        }
    }
    private void Refund(int s) {
        for (int p=0; p<caps.Length; p++) {
            int i=s*caps.Length+p; used[p]-=charges[i]; charges[i]=0;
        }
        receipts[s]=null; valueActive[s]=false; generations[s]++;
    }
    public Receipt? Reserve(ReadOnlySpan<ulong?> request) {
        lock (gate) {
            int s=Prepare(request);
            if (s<0) return null;
            // Compatibility receipt still allocates, before debit.
            var receipt=new Receipt();
            Debit(s); receipts[s]=receipt;
            return receipt;
        }
    }
    public bool TryReserveValue(ReadOnlySpan<ulong?> request, out ValueReceipt receipt) {
        lock (gate) {
            receipt=default;
            int s=Prepare(request);
            if(s<0) return false;
            Debit(s); valueActive[s]=true;
            receipt=new ValueReceipt(this,s,generations[s]);
            return true;
        }
    }
    public bool AcknowledgeReclaim(Receipt? receipt) {
        if(receipt is null) return false;
        lock (gate) {
            for(int s=0; s<receipts.Length; s++) {
                if(!ReferenceEquals(receipts[s],receipt)) continue;
                Refund(s); return true;
            }
            return false;
        }
    }
    public bool AcknowledgeReclaimValue(ValueReceipt receipt) {
        if(!ReferenceEquals(receipt.Issuer,this)) return false;
        lock (gate) {
            int s=receipt.Slot;
            if(s<0 || s>=valueActive.Length || !valueActive[s] ||
                generations[s]!=receipt.Generation) return false;
            Refund(s); return true;
        }
    }
    public bool SnapshotInto(Span<ulong> output) {
        lock (gate) {
            if (output.Length != used.Length) return false;
            used.AsSpan().CopyTo(output); return true;
        }
    }
}
