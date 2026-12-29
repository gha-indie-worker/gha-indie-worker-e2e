#pragma once

#include <atomic>
#include <cstddef>
#include <cstdint>
#include <deque>
#include <exception>
#include <functional>
#include <memory>
#include <limits>
#include <list>
#include <new>
#include <map>
#include <mutex>
#include <stdexcept>
#include <string>
#include <unordered_map>
#include <utility>
#include <vector>

namespace oreslang::runtime {

class TaskCancellation final : public std::enable_shared_from_this<TaskCancellation> {
private:
#ifdef ORESLANG_TASK_CANCELLATION_TESTING
    friend struct TaskCancellationTestAccess;
#endif
    struct Registration;
    using DispatchQueue = std::list<std::function<void()>>;
    using RegistrationMap = std::map<std::uint64_t, std::shared_ptr<Registration>>;

public:
    using Ptr = std::shared_ptr<TaskCancellation>;

    class Subscription final {
    public:
        Subscription() = default;

        void close() const noexcept {
            if (registration_) registration_->close();
        }

        explicit operator bool() const noexcept { return bool(registration_); }

    private:
        friend class TaskCancellation;
        explicit Subscription(std::shared_ptr<Registration> registration)
            : registration_(std::move(registration)) {}

        std::shared_ptr<Registration> registration_;
    };

    static Ptr root() { return Ptr(new TaskCancellation()); }

    Ptr child() {
        std::lock_guard<std::mutex> guard(graph_mutex());
        if (retired_ || child_admission_sealed_)
            throw std::logic_error("cannot spawn from sealed task authority");

        Ptr self = shared_from_this();
        Ptr result(new TaskCancellation());
        // Prepare inherited state before publishing either relationship.
        if (cancelled_) {
            ownership_preparation_checkpoint();
            result->cancellation_reason_ = cancellation_reason_;
            result->cancelled_ = true;
            result->revocation_complete_ = true;
            result->cancellation_delivery_complete_ = true;
        }
        insert_child_relationships_locked(self, result, !cancelled_);
        result->lifetime_parent_ = self;
        if (!cancelled_) result->owner_ = self;
        return result;
    }

    bool is_cancelled() const {
        std::lock_guard<std::mutex> guard(graph_mutex());
        return cancelled_;
    }

    std::string cancellation_reason() const {
        std::lock_guard<std::mutex> guard(graph_mutex());
        return cancellation_reason_;
    }
    /*
     * Native scheduler admission shares the same linearization point with
     * cancellation AND retirement. Only bounded, non-reentrant C store
     * operations may be supplied: never run guest code, call a Task method,
     * suspend, or retain this lock across a scheduler callback.
     */
    template <typename Operation>
    bool with_active_authority(Operation&& operation) const {
        std::lock_guard<std::mutex> guard(graph_mutex());
        if (retired_ || cancelled_) return false;
        return static_cast<bool>(std::forward<Operation>(operation)());
    }


    std::size_t owned_child_count() const {
        std::lock_guard<std::mutex> guard(graph_mutex());
        return children_.size();
    }

    bool is_owned_by(const Ptr& expected_owner) const {
        std::lock_guard<std::mutex> guard(graph_mutex());
        return owner_.lock() == expected_owner;
    }

    void adopt_into(const Ptr& new_owner) {
        if (!new_owner) throw std::invalid_argument("new owner is null");
        std::function<void()> notify_previous_owner;
        {
            std::lock_guard<std::mutex> guard(graph_mutex());
            if (retired_) throw std::logic_error("cannot transfer retired task");
            if (new_owner->retired_ || new_owner->child_admission_sealed_)
                throw std::logic_error("cannot adopt into sealed task owner");
            if (cancelled_) throw std::logic_error("cannot transfer cancelled task");
            if (new_owner->cancelled_)
                throw std::logic_error("cannot adopt into cancelled owner");

            Ptr current_owner = owner_.lock();
            if (!current_owner)
                throw std::logic_error("cannot transfer a root authority");

            for (Ptr cursor = new_owner; cursor; cursor = cursor->owner_.lock()) {
                if (cursor.get() == this)
                    throw std::invalid_argument("ownership cycle");
            }
            if (current_owner == new_owner) return;

            // Both new relationships must be installed before either old
            // relationship is removed. The graph lock hides staging; failure
            // rolls back only newly inserted entries and emits no notice.
            Ptr self = shared_from_this();
            insert_child_relationships_locked(new_owner, self, true);
            current_owner->children_.erase(this);
            owner_ = new_owner;
            notify_previous_owner = detach_lifetime_parent_locked();
            lifetime_parent_ = new_owner;
        }
        if (notify_previous_owner) notify_previous_owner();
    }

    bool cancel(std::string reason = "cancelled") {
        validate_reason(reason);
        struct Entry {
            Ptr node;
            std::string reason;
            RegistrationMap revokers;
            RegistrationMap observers;
        };
        DispatchQueue prepared;
        {
            std::lock_guard<std::mutex> guard(graph_mutex());
            if (retired_ || cancelled_) return false;

            // All fallible allocation precedes any authority mutation.
            // Breadth-first discovery retains strong references and a reason
            // copy per node, so commit needs only swaps and erases.
            auto batch = std::make_shared<std::vector<Entry>>();
            auto add = [&](const Ptr& node) {
#ifdef ORESLANG_TASK_CANCELLATION_TESTING
                auto& remaining = fail_batch_after();
                if (remaining == 0) {
                    remaining = -1;
                    throw std::bad_alloc();
                }
                if (remaining > 0) --remaining;
#endif
                batch->push_back(Entry{node, reason, {}, {}});
            };
            add(shared_from_this());
            for (std::size_t i = 0; i < batch->size(); ++i) {
                Ptr node = (*batch)[i].node;
                for (const auto& entry : node->children_) {
                    if (!entry.second->cancelled_) add(entry.second);
                }
            }
            prepare_dispatch(prepared, [batch] {
                std::exception_ptr first_failure;
                for (auto& entry : *batch) deliver_all(entry.revokers, first_failure);
                {
                    std::lock_guard<std::mutex> guard(graph_mutex());
                    for (auto& entry : *batch) {
                        entry.node->revocation_complete_ = true;
                        // Observers admitted while revokers ran are included.
                        entry.observers.swap(entry.node->observers_);
                    }
                }
                for (auto& entry : *batch) deliver_all(entry.observers, first_failure);
                for (auto& entry : *batch) {
                    std::function<void()> notify;
                    {
                        std::lock_guard<std::mutex> guard(graph_mutex());
                        entry.node->cancellation_delivery_complete_ = true;
                        notify = entry.node->finish_lifetime_retirement_locked();
                    }
                    if (notify) {
                        try { notify(); }
                        catch (...) { if (!first_failure) first_failure = std::current_exception(); }
                    }
                }
                if (first_failure) std::rethrow_exception(first_failure);
            });

            // Commit: no allocation, no guest calls, no lost hook ownership.
            for (auto& entry : *batch) {
                auto& node = entry.node;
                node->cancellation_reason_.swap(entry.reason);
                node->cancelled_ = true;
                node->children_.clear();
                if (Ptr owner = node->owner_.lock()) owner->children_.erase(node.get());
                node->owner_.reset();
                entry.revokers.swap(node->revokers_);
            }
        }
        dispatch_prepared(prepared);
        return true;
    }

    void retire() {
        RegistrationMap retire_revokers;
        RegistrationMap detached_observers;
        std::vector<std::shared_ptr<Registration>> detached_links;
        std::function<void()> notify_lifetime_parent;
        {
            std::lock_guard<std::mutex> guard(graph_mutex());
            if (retired_) return;
            if (!lifetime_children_.empty())
                throw std::logic_error("cannot retire authority with live children");

            retired_ = true;
            detached_links.swap(upstream_links_);
            if (Ptr owner = owner_.lock()) owner->children_.erase(this);
            owner_.reset();
            // Fence admission immediately but retain lifetime membership
            // until the captured cancellation batch and retirement work finish.

            /*
             * Retiring a Task authority must revoke its outstanding native
             * wait registrations, not silently orphan them. Cancellation
             * and retirement share one revocation linearization boundary.
             */
            retire_revokers.swap(revokers_);
            if (!cancelled_ || revocation_complete_) {
                detached_observers.swap(observers_);
            }
        }

        std::exception_ptr first_failure;
        deliver_all(retire_revokers, first_failure);
        for (const auto& entry : detached_observers) entry.second->close();
        for (const auto& registration : detached_links) registration->close();
        {
            std::lock_guard<std::mutex> guard(graph_mutex());
            retirement_cleanup_complete_ = true;
            notify_lifetime_parent = finish_lifetime_retirement_locked();
        }
        if (notify_lifetime_parent) {
            try { notify_lifetime_parent(); }
            catch (...) { if (!first_failure) first_failure = std::current_exception(); }
        }
        if (first_failure) std::rethrow_exception(first_failure);
    }

    bool seal_and_observe_child_quiescence(std::function<void()> on_drained) {
        if (!on_drained) throw std::invalid_argument("child completion observer is empty");
        std::lock_guard<std::mutex> guard(graph_mutex());
        if (retired_) return true;
        if (child_admission_sealed_)
            throw std::logic_error("child completion observer already registered");
        child_admission_sealed_ = true;
        if (lifetime_children_.empty()) return true;
        children_drained_ = std::move(on_drained);
        return false;
    }

    Subscription on_revoke(std::function<void()> hook) {
        return register_hook(std::move(hook), true);
    }

    Subscription on_cancel(std::function<void()> hook) {
        return register_hook(std::move(hook), false);
    }

    Subscription link_cancellation_from(const Ptr& source) {
        if (!source) throw std::invalid_argument("cancellation source is null");
        if (source.get() == this) throw std::invalid_argument("self cancellation link");

        std::weak_ptr<TaskCancellation> weak_target = shared_from_this();
        std::weak_ptr<TaskCancellation> weak_source = source;
        Subscription link = source->on_cancel([weak_target, weak_source]() {
            Ptr target = weak_target.lock();
            Ptr source_node = weak_source.lock();
            if (!target || !source_node) return;
            std::string reason = source_node->cancellation_reason();
            if (reason.empty()) reason = "cancelled";
            if (reason.rfind("linked:", 0) != 0) reason = "linked:" + reason;
            if (reason.size() > max_reason_length) reason.resize(max_reason_length);
            target->cancel(std::move(reason));
        });

        bool discard = false;
        {
            std::lock_guard<std::mutex> guard(graph_mutex());
            discard = retired_;
            if (!discard && link.registration_) upstream_links_.push_back(link.registration_);
        }
        if (discard) link.close();
        return link;
    }

private:
    static constexpr std::size_t max_reason_length = 256;

    struct Registration final {
        std::weak_ptr<TaskCancellation> source;
        std::uint64_t id = 0;
        bool revoke = false;
        std::function<void()> hook;
        std::atomic<bool> active{true};

        void deliver() {
            if (!active.exchange(false, std::memory_order_acq_rel)) return;
            auto call = std::move(hook);
            source.reset();
            if (call) call();
        }

        void close() noexcept {
            if (!active.exchange(false, std::memory_order_acq_rel)) return;
            Ptr source_node = source.lock();
            if (source_node && id != 0) {
                std::lock_guard<std::mutex> guard(graph_mutex());
                auto& registrations = revoke ? source_node->revokers_ : source_node->observers_;
                registrations.erase(id);
            }
            source.reset();
            hook = {};
        }
    };

    TaskCancellation() = default;

    static void ownership_preparation_checkpoint() {
#ifdef ORESLANG_TASK_CANCELLATION_TESTING
        auto& remaining = fail_ownership_after();
        if (remaining == 0) {
            remaining = -1;
            throw std::bad_alloc();
        }
        if (remaining > 0) --remaining;
#endif
    }

    // Caller holds graph_mutex and retains both objects across rollback.
    // No callbacks or old-relationship changes until both insertions succeed.
    static void insert_child_relationships_locked(const Ptr& parent, const Ptr& child,
                                                   bool active_owner) {
        ownership_preparation_checkpoint();
        const auto lifetime = parent->lifetime_children_.emplace(child.get(), child);
        if (!lifetime.second) throw std::logic_error("duplicate lifetime child");
        try {
            if (active_owner) {
                ownership_preparation_checkpoint();
                if (!parent->children_.emplace(child.get(), child).second)
                    throw std::logic_error("duplicate owned child");
            }
        } catch (...) {
            parent->lifetime_children_.erase(lifetime.first);
            throw;
        }
    }

    Subscription register_hook(std::function<void()> hook, bool revoke) {
        if (!hook) throw std::invalid_argument("cancellation hook is empty");
        auto registration = std::make_shared<Registration>();
        registration->source = shared_from_this();
        registration->revoke = revoke;
        registration->hook = std::move(hook);

        bool deliver = false;
        bool discard = false;
        DispatchQueue prepared;
        {
            std::lock_guard<std::mutex> guard(graph_mutex());
            /*
             * A registration racing retirement must also be revoked:
             * otherwise a stale retired authority could admit a new await.
             * Cancellation observers remain suppressed after retirement.
             */
            discard = retired_ && !revoke;
            deliver = (retired_ && revoke) ||
                      (!retired_ && cancelled_ && (revoke || revocation_complete_));
            // An immediate callback admitted before the logical retirement
            // fence still owns a delivery obligation, even when dispatch()
            // queues it reentrantly. Post-fence cleanup has no lifetime
            // admission authority and does not reopen detached membership.
            if (deliver) {
                const bool tracked = !retired_;
                if (tracked && immediate_delivery_debt_ == std::numeric_limits<std::size_t>::max())
                    throw std::overflow_error("immediate callback debt exhausted");
                // Prepare both the callable and its queue node before debt
                // admission. A preparation exception rejects registration
                // without a published obligation. Splice cannot allocate.
                prepare_dispatch(prepared, [registration, authority = shared_from_this(), tracked] {
                    std::exception_ptr first_failure;
                    try { registration->deliver(); }
                    catch (...) { first_failure = std::current_exception(); }
                    if (tracked) {
                        try { authority->finish_immediate_delivery(); }
                        catch (...) { if (!first_failure) first_failure = std::current_exception(); }
                    }
                    if (first_failure) std::rethrow_exception(first_failure);
                });
                if (tracked) ++immediate_delivery_debt_;
            }
            if (!discard && !deliver) {
                // IDs are only compared inside this authority. Allocate in
                // insertion order under the graph lock; immediate delivery
                // and discard do not consume an identity.
                if (last_registration_id_ == std::numeric_limits<std::uint64_t>::max() - 1)
                    throw std::overflow_error("task cancellation registration identities exhausted");
                registration->id = last_registration_id_ + 1;
                const auto inserted = (revoke ? revokers_ : observers_).emplace(
                    registration->id, registration);
                if (!inserted.second)
                    throw std::logic_error("task cancellation registration identity collision");
                last_registration_id_ = registration->id;
            }
        }
        if (discard) registration->close();
        else if (deliver) dispatch_prepared(prepared);
        return Subscription(std::move(registration));
    }

    void finish_immediate_delivery() {
        std::function<void()> notify;
        {
            std::lock_guard<std::mutex> guard(graph_mutex());
            if (immediate_delivery_debt_ == 0)
                throw std::logic_error("immediate callback debt underflow");
            --immediate_delivery_debt_;
            notify = finish_lifetime_retirement_locked();
        }
        if (notify) notify();
    }

    // Logical retirement is nonblocking, including from within a callback.
    // Covers captured hooks and immediate delivery admitted before retirement,
    // not post-fence cleanup or external scheduler resources.
    std::function<void()> finish_lifetime_retirement_locked() {
        if (!retired_ || !retirement_cleanup_complete_ || immediate_delivery_debt_ != 0 ||
                (cancelled_ && !cancellation_delivery_complete_)) return {};
        return detach_lifetime_parent_locked();
    }

    std::function<void()> detach_lifetime_parent_locked() {
        Ptr previous = lifetime_parent_.lock();
        lifetime_parent_.reset();
        if (!previous) return {};
        previous->lifetime_children_.erase(this);
        if (!previous->lifetime_children_.empty()) return {};
        auto ready = std::move(previous->children_drained_);
        previous->children_drained_ = {};
        return ready;
    }

    static void validate_reason(const std::string& reason) {
        const auto nonblank = reason.find_first_not_of(" \t\r\n\f\v");
        if (reason.empty() || nonblank == std::string::npos || reason.size() > max_reason_length)
            throw std::invalid_argument("reason must contain 1..256 nonblank characters");
    }

    static void deliver_all(const RegistrationMap& hooks,
                            std::exception_ptr& first_failure) {
        for (const auto& entry : hooks) {
            try {
                entry.second->deliver();
            } catch (...) {
                if (!first_failure) first_failure = std::current_exception();
            }
        }
    }

#ifdef ORESLANG_TASK_CANCELLATION_TESTING
    static int& fail_ownership_after() {
        static thread_local int remaining = -1;
        return remaining;
    }
    static int& fail_batch_after() {
        static thread_local int remaining = -1;
        return remaining;
    }
    static bool& fail_next_dispatch_preparation() {
        static thread_local bool fail = false;
        return fail;
    }
#endif
    template<class Action>
    static void prepare_dispatch(DispatchQueue& prepared, Action&& action) {
#ifdef ORESLANG_TASK_CANCELLATION_TESTING
        if (std::exchange(fail_next_dispatch_preparation(), false)) throw std::bad_alloc();
#endif
        prepared.emplace_back(std::forward<Action>(action));
    }

    static void dispatch_prepared(DispatchQueue& prepared) {
        static thread_local bool draining = false;
        static thread_local DispatchQueue queue;
        static_assert(noexcept(queue.splice(queue.end(), prepared)),
                      "committing prepared callbacks must not allocate");
        queue.splice(queue.end(), prepared);
        if (draining) return;
        draining = true;
        std::exception_ptr first_failure;
        while (!queue.empty()) {
            auto current = std::move(queue.front());
            queue.pop_front();
            try {
                current();
            } catch (...) {
                if (!first_failure) first_failure = std::current_exception();
            }
        }
        draining = false;
        if (first_failure) std::rethrow_exception(first_failure);
    }

    static std::mutex& graph_mutex() {
        static std::mutex mutex;
        return mutex;
    }

    std::unordered_map<TaskCancellation*, Ptr> children_;
    std::unordered_map<TaskCancellation*, Ptr> lifetime_children_;
    // Registration ids are monotonic; ordered maps preserve deterministic
    // same-authority hook delivery and match Java's LinkedHashSet contract.
    std::uint64_t last_registration_id_ = 0;
    RegistrationMap revokers_;
    RegistrationMap observers_;
    std::vector<std::shared_ptr<Registration>> upstream_links_;
    std::weak_ptr<TaskCancellation> owner_;
    std::weak_ptr<TaskCancellation> lifetime_parent_;
    std::function<void()> children_drained_;
    bool child_admission_sealed_ = false;
    bool retired_ = false;
    bool cancelled_ = false;
    bool revocation_complete_ = false;
    bool cancellation_delivery_complete_ = false;
    bool retirement_cleanup_complete_ = false;
    std::size_t immediate_delivery_debt_ = 0;
    std::string cancellation_reason_;
};

}  // namespace oreslang::runtime
