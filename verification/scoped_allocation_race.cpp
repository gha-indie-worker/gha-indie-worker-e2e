// Independent scopes, shared ledger; controlled release overlap with real malloc/free.
#include "MultiPoolScopedAllocationV1.hpp"
#include <barrier>
#include <iostream>
#include <stdexcept>
#include <thread>
using namespace atto_multi_pool_v1;
using L = Ledger<2, 3>;
void req(bool ok) { if (!ok) throw std::runtime_error("scope race mismatch"); }
struct BlockingBacking {
    std::barrier<>& entered;
    std::barrier<>& proceed;
    bool fail_second;
    unsigned attempts = 0, frees = 0;
    void* allocate(std::size_t n) noexcept {
        if (++attempts == 2 && fail_second) return nullptr;
        return std::malloc(n);
    }
    void release(void* p) noexcept {
        if (++frees == 1) { entered.arrive_and_wait(); proceed.arrive_and_wait(); }
        std::free(p);
    }
};
int main() {
    unsigned rounds = 0;
    for (bool fail : {false,true}) for (unsigned i=0;i<128;++i) {
        L ledger({8,8});
        auto peer = ledger.reserve({2,2}); req(bool(peer));
        std::barrier entered(2), proceed(2);
        BlockingBacking backing{entered,proceed,fail};
        bool valid = false;
        std::thread worker([&] {
            ScopedAllocation<2,3,BlockingBacking> scope(ledger,backing,{6,6});
            valid=scope.valid();
        });
        entered.arrive_and_wait();
        // While actual free is blocked, the entire vector must remain charged.
        const auto during = ledger.used();
        auto premature = ledger.reserve({1,1});
        const bool peer_reclaimed = ledger.acknowledge_reclaim(*peer);
        const auto after_peer = ledger.used();
        auto contender = ledger.reserve({2,2});
        const auto after_contender = ledger.used();
        proceed.arrive_and_wait(); worker.join();
        req(during==L::Counts{8,8} && !premature && peer_reclaimed);
        req(after_peer==L::Counts{6,6} && contender && after_contender==L::Counts{8,8});
        req(valid==!fail && backing.frees==(fail?1u:2u));
        req(ledger.used()==L::Counts{2,2});
        req(ledger.acknowledge_reclaim(*contender) && ledger.used()==L::Counts{});
        ++rounds;
    }
    std::cout << "SCOPED_ALLOCATION_RACE_PASS rounds=" << rounds << " rollback=128 success=128\n";
}
