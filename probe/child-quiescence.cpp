// Diagnostic witness, not a passing physical-retirement contract test.
#include "oreslang/runtime/TaskCancellation.hpp"
#include <atomic>
#include <chrono>
#include <future>
#include <iostream>
#include <thread>
using oreslang::runtime::TaskCancellation;
using namespace std::chrono_literals;
int main() {
    auto parent = TaskCancellation::root();
    auto child = parent->child();
    std::promise<void> entered, release, notice;
    auto entered_future = entered.get_future();
    auto released = release.get_future().share();
    auto notified = notice.get_future();
    std::atomic<bool> running{false}, early{false}, cancel_error{false}, retire_error{false};
    auto subscription = child->on_revoke([&] {
        running.store(true);
        entered.set_value();
        released.wait();
        running.store(false);
    });
    if (parent->seal_and_observe_child_quiescence([&] {
        early.store(running.load());
        notice.set_value();
    })) return 2;
    std::thread canceller([&] { try { if (!child->cancel()) cancel_error=true; } catch (...) { cancel_error=true; } });
    if (entered_future.wait_for(5s) != std::future_status::ready) {
        release.set_value(); canceller.join(); return 3;
    }
    std::thread retire([&] { try { child->retire(); } catch (...) { retire_error=true; } });
    const bool before_release = notified.wait_for(3s) == std::future_status::ready;
    const bool witness = before_release && early.load() && running.load();
    release.set_value();
    canceller.join(); retire.join(); subscription.close();
    if (cancel_error || retire_error || notified.wait_for(2s) != std::future_status::ready || running) return 4;
    if (!witness) { std::cout << "NO_EARLY_NOTIFICATION_WITNESS\n"; return 5; }
    std::cout << "DIAGNOSTIC_WITNESS parent_child_quiescence_notified_while_child_revoker_running\n";
}
