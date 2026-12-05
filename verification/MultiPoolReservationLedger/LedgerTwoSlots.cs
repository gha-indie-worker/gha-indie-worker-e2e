using System.Numerics;
using L = Ores.Net.Runtime.MultiPoolReservationLedgerV1;

static class LedgerTwoSlots {
    static readonly ulong[] V = {0, 1, 2, 1UL << 63, ulong.MaxValue};
    static void Require(bool ok) { if (!ok) throw new InvalidOperationException("two-slot ledger mismatch"); }
    static ulong?[] Request(ulong a, ulong b, int m) => new ulong?[] {
        (m & 1) != 0 ? a : null, (m & 2) != 0 ? b : null };
    static ulong[] Charge(ulong?[] r) => new[] {r[0] ?? 0UL, r[1] ?? 0UL};
    static bool Fits(ulong[] u, ulong[] d, ulong[] cap, int m) =>
        m != 0 && (BigInteger)u[0] + d[0] <= cap[0] && (BigInteger)u[1] + d[1] <= cap[1];
    static void Counts(L ledger, ulong[] want) {
        Span<ulong> actual = stackalloc ulong[2];
        Require(ledger.SnapshotInto(actual) && actual.SequenceEqual(want));
    }
    public static void Run() {
        int histories = 0, secondAccepted = 0, both = 0;
        foreach (ulong c0 in V) foreach (ulong c1 in V)
        foreach (ulong a0 in V) foreach (ulong a1 in V)
        foreach (ulong b0 in V) foreach (ulong b1 in V)
        for (int m = 0; m < 4; ++m) for (int n = 0; n < 4; ++n) {
            ulong[] cap = {c0, c1}, zero = {0, 0};
            var l = new L(cap, 2);
            var ar = Request(a0, a1, m); var br = Request(b0, b1, n);
            var x = Charge(ar); var y = Charge(br);
            bool ok1 = Fits(zero, x, cap, m);
            var t = l.Reserve(ar); Require((t is not null) == ok1);
            var u = ok1 ? x : zero; Counts(l, u);
            bool ok2 = Fits(u, y, cap, n);
            var v = l.Reserve(br); Require((v is not null) == ok2);
            var w = ok2 ? new[] {checked(u[0] + y[0]), checked(u[1] + y[1])} : u;
            Counts(l, w);
            if (ok2) ++secondAccepted;
            if (ok1 && ok2) {
                ++both; Require(!ReferenceEquals(t, v));
                Require(l.Reserve(new ulong?[] {0, 0}) is null); Counts(l, w);
            }
            if ((histories & 1) == 0) {
                if (t is not null) { Require(l.AcknowledgeReclaim(t)); Require(!l.AcknowledgeReclaim(t)); Counts(l, ok2 ? y : zero); }
                if (v is not null) Require(l.AcknowledgeReclaim(v));
            } else {
                if (v is not null) { Require(l.AcknowledgeReclaim(v)); Require(!l.AcknowledgeReclaim(v)); Counts(l, u); }
                if (t is not null) Require(l.AcknowledgeReclaim(t));
            }
            Counts(l, zero);
            var z = l.Reserve(new ulong?[] {0, 0});
            Require(z is not null && !ReferenceEquals(z, t) && !ReferenceEquals(z, v));
            Require(!l.AcknowledgeReclaim(t) && !l.AcknowledgeReclaim(v));
            Require(l.AcknowledgeReclaim(z)); Counts(l, zero); ++histories;
        }
        Require((histories, secondAccepted, both) == (250000, 86569, 33594));
        Console.WriteLine($"LEDGER_TWO_SLOTS_PASS histories={histories} second_accepted={secondAccepted} both={both}");
    }
}
