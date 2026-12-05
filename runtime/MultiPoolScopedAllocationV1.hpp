#pragma once
#include "MultiPoolReservationLedgerV1.hpp"
#include <cstdlib>
#include <exception>
#include <type_traits>

namespace atto_multi_pool_v1 {
// Trusted synchronous host allocator. Counts requested payload bytes, not
// allocator metadata, RSS, or operating-system page reclamation.
struct MallocBacking {
    void* allocate(std::size_t bytes) noexcept { return std::malloc(bytes); }
    void release(void* ptr) noexcept { std::free(ptr); }
};

// Ledger and backing must outlive this scope. No concurrent access to this
// object; borrowed data() pointers must not escape. Backing must synchronously
// relinquish each allocation on release and must not throw or reenter this scope.
template<std::size_t Pools, std::size_t Slots, class Backing = MallocBacking>
class ScopedAllocation final {
    using L = Ledger<Pools, Slots>;
    static_assert(noexcept(std::declval<Backing&>().allocate(std::size_t{})));
    static_assert(noexcept(std::declval<Backing&>().release(static_cast<void*>(nullptr))));
    L& ledger_;
    Backing& backing_;
    std::optional<typename L::Receipt> receipt_;
    std::array<void*, Pools> ptrs_{};
    void release_all() noexcept {
        if (!receipt_) return;
        for (auto& p : ptrs_) if (p) backing_.release(std::exchange(p, nullptr));
        // The ledger is debited until every allocation has been relinquished.
        if (!ledger_.acknowledge_reclaim(*receipt_)) std::terminate();
        receipt_.reset();
    }
public:
    ScopedAllocation(L& ledger, Backing& backing, const typename L::Request& request)
        : ledger_(ledger), backing_(backing) {
        const auto staged = request;
        for (const auto& n : staged)
            if (n && *n > std::numeric_limits<std::size_t>::max()) return;
        auto r = ledger_.reserve(staged);
        if (!r) return;
        receipt_.emplace(std::move(*r));
        for (std::size_t i = 0; i < Pools; ++i) {
            auto n = staged[i].value_or(0);
            if (!n) continue;
            ptrs_[i] = backing_.allocate(static_cast<std::size_t>(n));
            if (!ptrs_[i]) { release_all(); return; }
        }
    }
    ~ScopedAllocation() noexcept { release_all(); }
    ScopedAllocation(const ScopedAllocation&) = delete;
    ScopedAllocation& operator=(const ScopedAllocation&) = delete;
    ScopedAllocation(ScopedAllocation&&) = delete;
    ScopedAllocation& operator=(ScopedAllocation&&) = delete;
    [[nodiscard]] bool valid() const noexcept { return receipt_.has_value(); }
    [[nodiscard]] void* data(std::size_t pool) const noexcept {
        return pool < Pools ? ptrs_[pool] : nullptr;
    }
};
} // namespace atto_multi_pool_v1
