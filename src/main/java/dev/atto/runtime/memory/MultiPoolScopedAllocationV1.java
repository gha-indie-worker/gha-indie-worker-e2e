package dev.atto.runtime.memory;

import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;
import java.lang.foreign.ValueLayout;
import java.util.Objects;

/** Trusted, thread-confined native backing; no segment or pointer escapes.
 * Requested payload bytes only, not RSS. Always close explicitly.
 * The ledger retains the full charge until the arena has closed.
 */
public final class MultiPoolScopedAllocationV1 implements AutoCloseable {
    private final MultiPoolReservationLedgerV1 ledger;
    private final Arena arena;
    private final MemorySegment[] buffers;
    private final Thread owner = Thread.currentThread();
    private long receipt;
    private boolean released;

    private MultiPoolScopedAllocationV1(MultiPoolReservationLedgerV1 ledger, int pools) {
        this.ledger = ledger;
        buffers = new MemorySegment[pools];
        arena = Arena.ofConfined();
    }

    public static MultiPoolScopedAllocationV1 try_open(
            MultiPoolReservationLedgerV1 ledger, boolean[] selected, long[] amounts) {
        return open(ledger, selected, amounts, 0);
    }

    // Package-local fault injection, no caller-supplied allocator or pointer.
    static MultiPoolScopedAllocationV1 open(
            MultiPoolReservationLedgerV1 ledger, boolean[] selected, long[] amounts, int fail) {
        Objects.requireNonNull(ledger);
        boolean[] chosen = selected.clone();
        long[] sizes = amounts.clone();
        if (chosen.length != sizes.length || fail < 0) return null;
        Objects.requireNonNull(selected);
        Objects.requireNonNull(amounts);
        // Same bounded request metadata profile as the managed native adapter.
        if (selected.length < 1 || selected.length > 64 || selected.length != amounts.length || fail < 0) return null;
        boolean[] chosen = selected.clone();
        long[] sizes = amounts.clone();
        for (int p = 0; p < sizes.length; p++) {
            if (!chosen[p]) sizes[p] = 0;
            if (sizes[p] < 0) return null; // FFM byte size is signed long.
        }
        MultiPoolScopedAllocationV1 scope = new MultiPoolScopedAllocationV1(ledger, sizes.length);
        try {
            scope.receipt = ledger.reserve(chosen, sizes);
            if (scope.receipt == 0) { scope.close(); return null; }
            int ordinal = 0;
            for (int p = 0; p < sizes.length; p++) {
                if (sizes[p] == 0) continue;
                if (++ordinal == fail) { scope.close(); return null; }
                scope.buffers[p] = scope.arena.allocate(sizes[p], 1);
            }
            return scope;
        } catch (RuntimeException | Error failure) {
            try { scope.close(); } catch (RuntimeException | Error cleanup) {
                if (cleanup != failure) failure.addSuppressed(cleanup);
            }
            throw failure;
        }
    }

    private void check_owner() {
        if (Thread.currentThread() != owner) throw new IllegalStateException("foreign thread");
    }

    private MemorySegment buffer(int pool) {
        check_owner();
        if (released || receipt == 0) throw new IllegalStateException("closed");
        if (pool < 0 || pool >= buffers.length || buffers[pool] == null)
            throw new IndexOutOfBoundsException("pool");
        return buffers[pool];
    }

    public byte read(int pool, long offset) { return buffer(pool).get(ValueLayout.JAVA_BYTE, offset); }
    public void write(int pool, long offset, byte value) { buffer(pool).set(ValueLayout.JAVA_BYTE, offset, value); }
    public long size(int pool) { return buffer(pool).byteSize(); }

    @Override public void close() {
        check_owner();
        if (!released) {
            arena.close(); // If this throws, leave the charge intact.
            released = true;
        }
        if (receipt != 0) {
            if (!ledger.acknowledge_reclaim(receipt))
                throw new IllegalStateException("reclaim acknowledgement failed");
            receipt = 0;
        }
    }
}
