package dev.atto.runtime.memory;

import java.util.concurrent.atomic.AtomicLong;

/** Trusted host accounting candidate; no guest pointer authority or implicit refund.
 * Tokens are process/class-loader-local values, not serializable capabilities.
 * Caller must keep request arrays stable for the duration of reserve.
 */
public final class MultiPoolReservationLedgerV1 {
    private static final AtomicLong NEXT = new AtomicLong(1L);
    private final long[] caps, used, tokens, scratch;
    private final long[][] charges;

    public MultiPoolReservationLedgerV1(long[] caps, int slots) {
        if (caps.length == 0 || slots <= 0 || slots > 65536)
            throw new IllegalArgumentException("capacity");
        this.caps = caps.clone();
        used = new long[caps.length];
        scratch = new long[caps.length];
        tokens = new long[slots];
        charges = new long[slots][caps.length];
    }

    // Zero is permanent exhaustion. No wrap or reissue; all ledger instances
    // of this loaded class share the namespace. Tokens are opaque to guest code.
    private static long mint() {
        for (;;) {
            long n = NEXT.get();
            if (n == 0) return 0;
            if (NEXT.compareAndSet(n, n + 1)) return n;
        }
    }

    /** Returns zero on denial. Amounts and capacities are unsigned bit patterns. */
    public synchronized long reserve(boolean[] selected, long[] amounts) {
        if (selected.length != caps.length || amounts.length != caps.length) return 0;
        boolean any = false;
        for (int p = 0; p < caps.length; p++) {
            boolean chosen = selected[p];
            long amount = chosen ? amounts[p] : 0;
            any |= chosen;
            scratch[p] = amount;
            if (Long.compareUnsigned(amount, caps[p] - used[p]) > 0) return 0;
        }
        if (!any) return 0;
        for (int s = 0; s < tokens.length; s++) {
            if (tokens[s] != 0) continue;
            long token = mint();
            if (token == 0) return 0;
            for (int p = 0; p < caps.length; p++) {
                charges[s][p] = scratch[p];
                used[p] += scratch[p];
            }
            tokens[s] = token;
            return token;
        }
        return 0;
    }

    /** Only trusted host owners may acknowledge actual physical reclamation. */
    public synchronized boolean acknowledge_reclaim(long token) {
        if (token == 0) return false;
        for (int s = 0; s < tokens.length; s++) {
            if (tokens[s] != token) continue;
            for (int p = 0; p < caps.length; p++) {
                used[p] -= charges[s][p];
                charges[s][p] = 0;
            }
            tokens[s] = 0;
            return true;
        }
        return false;
    }

    /** Copies the entire ledger under the same monitor into caller-owned storage. */
    public synchronized boolean snapshot_into(long[] out) {
        if (out.length != used.length) return false;
        System.arraycopy(used, 0, out, 0, used.length);
        return true;
    }
}
