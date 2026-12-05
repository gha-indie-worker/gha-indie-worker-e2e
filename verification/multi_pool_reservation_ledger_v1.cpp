#include "MultiPoolReservationLedgerV1.hpp"
#include <atomic>
#include <barrier>
#include <cassert>
#include <iostream>
#include <thread>

using L = atto_multi_pool_v1::Ledger<3, 2>;
int main() {
    const auto max = std::numeric_limits<std::uint64_t>::max();
    L l({max, 4, 5}), foreign({max, 4, 5});
    assert(!l.reserve({}));
    auto first = l.reserve({max, 3, std::nullopt});
    assert(first && (l.used() == L::Counts{max, 3, 0}));
    assert(!l.reserve({0, 2, 3}));
    assert(!l.reserve({1, 0, 0}));
    assert((l.used() == L::Counts{max, 3, 0}));
    auto second = l.reserve({std::nullopt, 1, 5});
    assert(second && (l.used() == L::Counts{max, 4, 5}));
    assert(!l.reserve({0, 0, 0})); // No receipt slots; zero is selected.
    assert(!foreign.acknowledge_reclaim(*first));
    assert(l.acknowledge_reclaim(*first));
    auto zero = l.reserve({0, std::nullopt, std::nullopt});
    assert(zero && !l.acknowledge_reclaim(*first));
    assert((l.used() == L::Counts{0, 1, 5}));
    assert(l.acknowledge_reclaim(*zero));
    assert(l.acknowledge_reclaim(*second));
    assert((l.used() == L::Counts{}));
    for (int i = 0; i < 128; ++i) {
        L shared({2, 2, 2});
        std::barrier start(3), held(3);
        std::atomic<int> wins{0};
        auto worker = [&](L::Request req) {
            start.arrive_and_wait();
            auto receipt = shared.reserve(req);
            if (receipt) ++wins;
            held.arrive_and_wait();
            held.arrive_and_wait();
            if (receipt) assert(shared.acknowledge_reclaim(*receipt));
        };
        std::thread a(worker, L::Request{2, 1, std::nullopt});
        std::thread b(worker, L::Request{1, std::nullopt, 2});
        start.arrive_and_wait(); held.arrive_and_wait();
        assert(wins == 1);
        auto counts = shared.used();
        assert((counts == L::Counts{2, 1, 0} || counts == L::Counts{1, 0, 2}));
        held.arrive_and_wait(); a.join(); b.join();
        assert((shared.used() == L::Counts{}));
    }
    std::cout << "MULTI_POOL_LEDGER_PASS 128 concurrent rounds\n";
}
