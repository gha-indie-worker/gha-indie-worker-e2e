//! Trusted-host actor task lifetime ledger (not a source Task compiler/runtime).
//! Actor execution and carrier authenticity MUST be checked by the native
//! scheduler before calling this ledger. No guest closure is executed here.
//! The ledger deliberately never invents a physical quiescence receipt.
use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActorIncarnation {
    pub id: u64,
    pub generation: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct TaskId(pub u64);

/// Logical replay fence only; the trusted scheduler must independently
/// authenticate the physical actor WAKE turn and the Future producer receipt.
/// Private fields prevent caller construction, not theft of a copied ticket.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TaskWakeTicket {
    owner: ActorIncarnation,
    task: TaskId,
    generation: u64,
}

/// Logical cleanup receipt. The trusted scheduler must independently prove
/// return of the exact physical cleanup turn and destruction of its captures.
/// Each ordinal is consumed once after the task leaves guest execution.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TaskCleanupReceipt {
    owner: ActorIncarnation,
    task: TaskId,
    ordinal: u8,
}
impl TaskCleanupReceipt {
    pub fn ordinal(self) -> u8 { self.ordinal }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskStage {
    Ready,
    Running,
    Suspending,
    Suspended,
    CleanupReady,
    Cleaning,
    Quarantined,
    Done,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskError {
    StaleActor,
    Stopped,
    Capacity,
    ExhaustedIds,
    MissingTask,
    InvalidTransition,
    ParentUnavailable,
    HasLiveChildren,
    NotQuiescent,
    Cancelled,
    ActorBusy,
    WakeRequired,
    InvalidWake,
    InvalidCleanup,
    Quarantined,
}
#[derive(Clone, Copy, Debug)]
struct Entry {
    parent: Option<TaskId>,
    stage: TaskStage,
    cancel_requested: bool,
    wake_generation: u64,
    cleanup_mask: u64,
    cleanup_receipt: Option<TaskCleanupReceipt>,
}

/// A bounded per-actor logical task ledger. `Done` records still count toward
/// the actor's completion barrier until the runtime explicitly calls `retire`.
/// An awaited Future producer does not hold the actor's physical carrier lease.
pub struct ActorTaskLedger {
    incarnation: ActorIncarnation,
    capacity: usize,
    next_id: u64,
    stopped: bool,
    tasks: BTreeMap<TaskId, Entry>,
}
impl ActorTaskLedger {
    pub fn new(incarnation: ActorIncarnation, capacity: usize) -> Result<Self, TaskError> {
        if incarnation.id == 0 || incarnation.generation == 0 || capacity == 0 || capacity > 1024 {
            return Err(TaskError::InvalidTransition);
        }
        Ok(Self { incarnation, capacity, next_id: 0, stopped: false, tasks: BTreeMap::new() })
    }
    fn check_owner(&self, owner: ActorIncarnation) -> Result<(), TaskError> {
        if owner != self.incarnation { Err(TaskError::StaleActor) } else { Ok(()) }
    }
    pub fn admit_in_authenticated_turn(
        &mut self, owner: ActorIncarnation, parent: Option<TaskId>
    ) -> Result<TaskId, TaskError> {
        self.check_owner(owner)?;
        if self.stopped { return Err(TaskError::Stopped); }
        // Check parent identity and lifecycle before revealing actor task
        // occupancy. A fabricated parent must never become a capacity oracle.
        if let Some(p) = parent {
            let entry = self.tasks.get(&p).ok_or(TaskError::ParentUnavailable)?;
            if entry.cancel_requested || entry.stage != TaskStage::Running {
                // A child may be admitted only while its actual parent owns
                // the actor turn, never by a late Future producer or after
                // that parent has suspended or settled.
                return Err(TaskError::ParentUnavailable);
            }
        }
        if self.tasks.len() >= self.capacity { return Err(TaskError::Capacity); }
        self.next_id = self.next_id.checked_add(1).ok_or(TaskError::ExhaustedIds)?;
        let id = TaskId(self.next_id);
        self.tasks.insert(id, Entry {
            parent, stage: TaskStage::Ready, cancel_requested: false, wake_generation: 0,
            cleanup_mask: 0, cleanup_receipt: None
        });
        Ok(id)
    }
    pub fn start_or_resume(
        &mut self, owner: ActorIncarnation, id: TaskId
    ) -> Result<(), TaskError> {
        self.check_owner(owner)?;
        if self.stopped { return Err(TaskError::Stopped); }
        // Validate identity and lifecycle before observing other running
        // tasks, so a forged TaskId never leaks actor scheduling state.
        let task = self.tasks.get(&id).ok_or(TaskError::MissingTask)?;
        if task.cancel_requested { return Err(TaskError::Cancelled); }
        if task.stage == TaskStage::Suspended { return Err(TaskError::WakeRequired); }
        if task.stage != TaskStage::Ready { return Err(TaskError::InvalidTransition); }
        // Suspended tasks are logical concurrency, not simultaneous
        // mutable execution on two physical carriers for one actor.
        if self.tasks.iter().any(|(other, task)|
            *other != id && matches!(task.stage, TaskStage::Running | TaskStage::Suspending | TaskStage::Cleaning)) {
            return Err(TaskError::ActorBusy);
        }
        self.tasks.get_mut(&id).expect("validated task").stage = TaskStage::Running;
        Ok(())
    }
    /// This is a logical ticket consumption check. Only a physical actor WAKE
    /// callback may call it after checking the scheduler's exact incarnation,
    /// carrier lease and trusted producer ticket. It does not do that itself.
    pub fn resume_from_authenticated_wake(
        &mut self, owner: ActorIncarnation, id: TaskId, ticket: TaskWakeTicket
    ) -> Result<(), TaskError> {
        self.check_owner(owner)?;
        if self.stopped { return Err(TaskError::Stopped); }
        // Reject wrong task/replay before revealing another actor turn state.
        let task = self.tasks.get(&id).ok_or(TaskError::MissingTask)?;
        if task.cancel_requested { return Err(TaskError::Cancelled); }
        if task.stage != TaskStage::Suspended || ticket.owner != owner
            || ticket.task != id || ticket.generation != task.wake_generation {
            return Err(TaskError::InvalidWake);
        }
        if self.tasks.iter().any(|(other, task)|
            *other != id && matches!(task.stage, TaskStage::Running | TaskStage::Suspending | TaskStage::Cleaning)) {
            return Err(TaskError::ActorBusy);
        }
        self.tasks.get_mut(&id).expect("validated task").stage = TaskStage::Running;
        Ok(())
    }
    pub fn suspend(
        &mut self, owner: ActorIncarnation, id: TaskId
    ) -> Result<TaskWakeTicket, TaskError> {
        self.check_owner(owner)?;
        if self.stopped { return Err(TaskError::Stopped); }
        let task = self.tasks.get_mut(&id).ok_or(TaskError::MissingTask)?;
        if task.cancel_requested { return Err(TaskError::Cancelled); }
        if task.stage != TaskStage::Running { return Err(TaskError::InvalidTransition); }
        task.wake_generation = task.wake_generation.checked_add(1)
            .ok_or(TaskError::ExhaustedIds)?;
        // This callback still owns the physical lease until the trusted
        // carrier has returned, not merely until the Future was registered.
        task.stage = TaskStage::Suspending;
        Ok(TaskWakeTicket { owner, task: id, generation: task.wake_generation })
    }
    /// Trusted scheduler-only physical-turn retirement acknowledgement.
    /// Logical Future readiness on an external producer cannot call this.
    pub fn confirm_suspended_turn_returned(
        &mut self, owner: ActorIncarnation, id: TaskId, ticket: TaskWakeTicket
    ) -> Result<(), TaskError> {
        self.check_owner(owner)?;
        let task = self.tasks.get_mut(&id).ok_or(TaskError::MissingTask)?;
        if task.stage != TaskStage::Suspending || ticket.owner != owner
            || ticket.task != id || ticket.generation != task.wake_generation {
            return Err(TaskError::InvalidWake);
        }
        task.stage = TaskStage::Suspended;
        Ok(())
    }
    /// Called only after the task's physical turn has returned.
    pub fn complete_turn(&mut self, owner: ActorIncarnation, id: TaskId) -> Result<(), TaskError> {
        self.check_owner(owner)?;
        let task = self.tasks.get_mut(&id).ok_or(TaskError::MissingTask)?;
        if task.stage != TaskStage::Running { return Err(TaskError::InvalidTransition); }
        task.stage = if task.cleanup_mask == 0 { TaskStage::Done } else { TaskStage::CleanupReady };
        Ok(())
    }
    fn is_descendant_or_self(&self, mut id: TaskId, ancestor: TaskId) -> bool {
        loop {
            if id == ancestor { return true; }
            let Some(parent) = self.tasks.get(&id).and_then(|task| task.parent) else {
                return false;
            };
            id = parent;
        }
    }
    /// Cancellation is a request. It does NOT imply physical completion.
    /// A completed parent's result remains settled, but live children are
    /// still marked for cancellation.
    pub fn request_cancel(
        &mut self, owner: ActorIncarnation, id: TaskId
    ) -> Result<(), TaskError> {
        self.check_owner(owner)?;
        if !self.tasks.contains_key(&id) { return Err(TaskError::MissingTask); }
        let descendants: Vec<_> = self.tasks.keys().copied()
            .filter(|child| self.is_descendant_or_self(*child, id)).collect();
        for child in descendants {
            self.tasks.get_mut(&child).expect("live descendant").cancel_requested = true;
        }
        Ok(())
    }
    pub fn stop(&mut self, owner: ActorIncarnation) -> Result<(), TaskError> {
        self.check_owner(owner)?;
        self.stopped = true;
        for task in self.tasks.values_mut() { task.cancel_requested = true; }
        Ok(())
    }
    /// Scheduler-owned cancellation cleanup callback for never-started or
    /// suspended tasks. An actively running guest turn MUST return first.
    pub fn cleanup_cancelled(
        &mut self, owner: ActorIncarnation, id: TaskId
    ) -> Result<(), TaskError> {
        self.check_owner(owner)?;
        let task = self.tasks.get_mut(&id).ok_or(TaskError::MissingTask)?;
        if !task.cancel_requested ||
            (task.stage != TaskStage::Ready && task.stage != TaskStage::Suspended) {
            return Err(TaskError::NotQuiescent);
        }
        task.stage = if task.cleanup_mask == 0 { TaskStage::Done } else { TaskStage::CleanupReady };
        Ok(())
    }
    /// Trusted compiler/runtime bridge: commit only a fully initialized
    /// contiguous capture ordinal. This ledger does not own guest captures.
    pub fn commit_cleanup(
        &mut self, owner: ActorIncarnation, id: TaskId, ordinal: u8
    ) -> Result<(), TaskError> {
        self.check_owner(owner)?;
        if self.stopped { return Err(TaskError::Stopped); }
        let task = self.tasks.get_mut(&id).ok_or(TaskError::MissingTask)?;
        if task.cancel_requested { return Err(TaskError::Cancelled); }
        if task.stage != TaskStage::Running || ordinal >= 64
            || u32::from(ordinal) != task.cleanup_mask.count_ones() {
            return Err(TaskError::InvalidCleanup);
        }
        task.cleanup_mask |= 1u64 << ordinal;
        Ok(())
    }
    /// Claim one LIFO cleanup handler after the guest turn has physically
    /// returned. STOP does not suppress cleanup; quarantine does.
    pub fn claim_cleanup(
        &mut self, owner: ActorIncarnation, id: TaskId
    ) -> Result<TaskCleanupReceipt, TaskError> {
        self.check_owner(owner)?;
        let task = self.tasks.get(&id).ok_or(TaskError::MissingTask)?;
        if task.stage != TaskStage::CleanupReady || task.cleanup_mask == 0
            || task.cleanup_receipt.is_some() {
            return Err(TaskError::InvalidCleanup);
        }
        if self.tasks.values().any(|t| t.stage == TaskStage::Quarantined) {
            return Err(TaskError::Quarantined);
        }
        if self.tasks.values().any(|t|
            matches!(t.stage, TaskStage::Running | TaskStage::Suspending | TaskStage::Cleaning)) {
            return Err(TaskError::ActorBusy);
        }
        let ordinal = (63 - task.cleanup_mask.leading_zeros()) as u8;
        let receipt = TaskCleanupReceipt { owner, task: id, ordinal };
        let task = self.tasks.get_mut(&id).expect("validated task");
        task.cleanup_receipt = Some(receipt);
        task.stage = TaskStage::Cleaning;
        Ok(receipt)
    }
    /// Only an authenticated scheduler receipt of physical return AND
    /// capture destruction may discharge the corresponding obligation.
    pub fn confirm_cleanup_turn_returned(
        &mut self, owner: ActorIncarnation, id: TaskId, receipt: TaskCleanupReceipt
    ) -> Result<(), TaskError> {
        self.check_owner(owner)?;
        let task = self.tasks.get_mut(&id).ok_or(TaskError::MissingTask)?;
        if task.stage != TaskStage::Cleaning || task.cleanup_receipt != Some(receipt) {
            return Err(TaskError::InvalidCleanup);
        }
        task.cleanup_mask &= !(1u64 << receipt.ordinal);
        task.cleanup_receipt = None;
        task.stage = if task.cleanup_mask == 0 { TaskStage::Done } else { TaskStage::CleanupReady };
        Ok(())
    }
    /// Incomplete cleanup retains its debt and stops the actor ledger. No
    /// further guest dispatch or cleanup claim can reclaim quarantined state.
    pub fn quarantine_cleanup_turn(
        &mut self, owner: ActorIncarnation, id: TaskId, receipt: TaskCleanupReceipt
    ) -> Result<(), TaskError> {
        self.check_owner(owner)?;
        let task = self.tasks.get(&id).ok_or(TaskError::MissingTask)?;
        if task.stage != TaskStage::Cleaning || task.cleanup_receipt != Some(receipt) {
            return Err(TaskError::InvalidCleanup);
        }
        self.stop(owner)?;
        let task = self.tasks.get_mut(&id).expect("validated task");
        task.cleanup_receipt = None;
        task.stage = TaskStage::Quarantined;
        Ok(())
    }
    /// Must follow proof that this exact task's physical callback/cleanup has
    /// returned. Never infer this from a Promise result or Future settlement.
    pub fn retire(&mut self, owner: ActorIncarnation, id: TaskId) -> Result<(), TaskError> {
        self.check_owner(owner)?;
        let task = self.tasks.get(&id).ok_or(TaskError::MissingTask)?;
        if task.stage != TaskStage::Done || task.cleanup_mask != 0 || task.cleanup_receipt.is_some() {
            return Err(TaskError::NotQuiescent);
        }
        if self.tasks.values().any(|entry| entry.parent == Some(id)) {
            return Err(TaskError::HasLiveChildren);
        }
        self.tasks.remove(&id);
        Ok(())
    }
    pub fn is_cancel_requested(&self, id: TaskId) -> Option<bool> {
        self.tasks.get(&id).map(|task| task.cancel_requested)
    }
    pub fn stage(&self, id: TaskId) -> Option<TaskStage> {
        self.tasks.get(&id).map(|task| task.stage)
    }
    pub fn outstanding(&self) -> usize { self.tasks.len() }
    pub fn is_physically_quiescent(&self) -> bool { self.tasks.is_empty() }
}

#[cfg(test)]
mod tests {
    use super::*;
    const OWNER: ActorIncarnation = ActorIncarnation { id: 7, generation: 11 };
    fn ledger(n: usize) -> ActorTaskLedger { ActorTaskLedger::new(OWNER, n).unwrap() }
    #[test]
    fn completed_parent_still_owns_and_cancels_nested_child() {
        let mut l = ledger(8);
        let p = l.admit_in_authenticated_turn(OWNER, None).unwrap();
        l.start_or_resume(OWNER, p).unwrap();
        let c = l.admit_in_authenticated_turn(OWNER, Some(p)).unwrap();
        l.complete_turn(OWNER, p).unwrap();
        assert_eq!(l.retire(OWNER, p), Err(TaskError::HasLiveChildren));
        l.request_cancel(OWNER, p).unwrap();
        assert_eq!(l.stage(p), Some(TaskStage::Done));
        assert_eq!(l.start_or_resume(OWNER, c), Err(TaskError::Cancelled));
        l.cleanup_cancelled(OWNER, c).unwrap();
        l.retire(OWNER, c).unwrap();
        l.retire(OWNER, p).unwrap();
        assert!(l.is_physically_quiescent());
    }
    #[test]
    fn stop_during_await_keeps_done_barrier_closed_until_cleanup() {
        let mut l = ledger(8);
        let t = l.admit_in_authenticated_turn(OWNER, None).unwrap();
        l.start_or_resume(OWNER, t).unwrap();
        let ticket = l.suspend(OWNER, t).unwrap();
        l.confirm_suspended_turn_returned(OWNER, t, ticket).unwrap();
        l.stop(OWNER).unwrap();
        assert_eq!(l.start_or_resume(OWNER, t), Err(TaskError::Stopped));
        assert_eq!(l.admit_in_authenticated_turn(OWNER, None), Err(TaskError::Stopped));
        assert!(!l.is_physically_quiescent());
        l.cleanup_cancelled(OWNER, t).unwrap();
        assert!(!l.is_physically_quiescent());
        l.retire(OWNER, t).unwrap();
        assert!(l.is_physically_quiescent());
    }
    #[test]
    fn running_task_cannot_be_cleanup_retired_by_stop() {
        let mut l = ledger(8);
        let t = l.admit_in_authenticated_turn(OWNER, None).unwrap();
        l.start_or_resume(OWNER, t).unwrap();
        l.stop(OWNER).unwrap();
        assert_eq!(l.cleanup_cancelled(OWNER, t), Err(TaskError::NotQuiescent));
        assert_eq!(l.retire(OWNER, t), Err(TaskError::NotQuiescent));
        l.complete_turn(OWNER, t).unwrap();
        l.retire(OWNER, t).unwrap();
        assert!(l.is_physically_quiescent());
    }
    #[test]
    fn quota_and_generation_fence() {
        let mut l = ledger(1);
        let t = l.admit_in_authenticated_turn(OWNER, None).unwrap();
        assert_eq!(l.admit_in_authenticated_turn(OWNER, None), Err(TaskError::Capacity));
        let stale = ActorIncarnation { id: 7, generation: 12 };
        assert_eq!(l.stop(stale), Err(TaskError::StaleActor));
        assert_eq!(l.start_or_resume(stale, t), Err(TaskError::StaleActor));
        l.start_or_resume(OWNER, t).unwrap();
        l.complete_turn(OWNER, t).unwrap();
        l.retire(OWNER, t).unwrap();
        assert!(l.admit_in_authenticated_turn(OWNER, None).is_ok());
    }
    #[test]
    fn missing_task_identity_precedes_actor_busy_signal() {
        let mut l = ledger(2);
        let running = l.admit_in_authenticated_turn(OWNER, None).unwrap();
        l.start_or_resume(OWNER, running).unwrap();
        let ghost = TaskId(999);
        assert_eq!(l.start_or_resume(OWNER, ghost), Err(TaskError::MissingTask));
        let bogus = TaskWakeTicket {
            owner: OWNER, task: ghost, generation: 1
        };
        assert_eq!(l.resume_from_authenticated_wake(OWNER, ghost, bogus),
            Err(TaskError::MissingTask));
        l.complete_turn(OWNER, running).unwrap();
        l.retire(OWNER, running).unwrap();
    }
    #[test]
    fn parent_must_be_actively_running_to_admit_nested_task() {
        let mut l = ledger(4);
        let parent = l.admit_in_authenticated_turn(OWNER, None).unwrap();
        assert_eq!(l.admit_in_authenticated_turn(OWNER, Some(parent)),
            Err(TaskError::ParentUnavailable));
        l.start_or_resume(OWNER, parent).unwrap();
        let child = l.admit_in_authenticated_turn(OWNER, Some(parent)).unwrap();
        l.start_or_resume(OWNER, child).unwrap_err(); // same mutable actor turn
        let wake = l.suspend(OWNER, parent).unwrap();
        l.confirm_suspended_turn_returned(OWNER, parent, wake).unwrap();
        assert_eq!(l.admit_in_authenticated_turn(OWNER, Some(parent)),
            Err(TaskError::ParentUnavailable));
        l.resume_from_authenticated_wake(OWNER, parent, wake).unwrap();
        l.complete_turn(OWNER, parent).unwrap();
        assert_eq!(l.admit_in_authenticated_turn(OWNER, Some(parent)),
            Err(TaskError::ParentUnavailable));
        l.request_cancel(OWNER, parent).unwrap();
        l.cleanup_cancelled(OWNER, child).unwrap();
        l.retire(OWNER, child).unwrap();
        l.retire(OWNER, parent).unwrap();
        assert!(l.is_physically_quiescent());
    }
    #[test]
    fn wake_replay_wrong_task_and_stale_incarnation_fail_closed() {
        let mut l = ledger(3);
        let a = l.admit_in_authenticated_turn(OWNER, None).unwrap();
        let b = l.admit_in_authenticated_turn(OWNER, None).unwrap();
        l.start_or_resume(OWNER, a).unwrap();
        let first = l.suspend(OWNER, a).unwrap();
        assert_eq!(l.resume_from_authenticated_wake(OWNER, a, first),
            Err(TaskError::InvalidWake));
        l.confirm_suspended_turn_returned(OWNER, a, first).unwrap();
        assert_eq!(l.resume_from_authenticated_wake(OWNER, b, first),
            Err(TaskError::InvalidWake));
        let stale = ActorIncarnation { id: OWNER.id, generation: OWNER.generation + 1 };
        assert_eq!(l.resume_from_authenticated_wake(stale, a, first),
            Err(TaskError::StaleActor));
        l.resume_from_authenticated_wake(OWNER, a, first).unwrap();
        assert_eq!(l.resume_from_authenticated_wake(OWNER, a, first),
            Err(TaskError::InvalidWake));
        let second = l.suspend(OWNER, a).unwrap();
        l.confirm_suspended_turn_returned(OWNER, a, second).unwrap();
        assert_ne!(first, second);
        assert_eq!(l.resume_from_authenticated_wake(OWNER, a, first),
            Err(TaskError::InvalidWake));
        l.resume_from_authenticated_wake(OWNER, a, second).unwrap();
        l.complete_turn(OWNER, a).unwrap();
        l.retire(OWNER, a).unwrap();
        l.start_or_resume(OWNER, b).unwrap();
        l.complete_turn(OWNER, b).unwrap();
        l.retire(OWNER, b).unwrap();
        assert!(l.is_physically_quiescent());
    }
    #[test]
    fn stop_revokes_late_wake_without_forging_physical_retirement() {
        let mut l = ledger(1);
        let t = l.admit_in_authenticated_turn(OWNER, None).unwrap();
        l.start_or_resume(OWNER, t).unwrap();
        let wake = l.suspend(OWNER, t).unwrap();
        l.confirm_suspended_turn_returned(OWNER, t, wake).unwrap();
        l.stop(OWNER).unwrap();
        assert_eq!(l.resume_from_authenticated_wake(OWNER, t, wake),
            Err(TaskError::Stopped));
        assert!(!l.is_physically_quiescent());
        l.cleanup_cancelled(OWNER, t).unwrap();
        assert!(!l.is_physically_quiescent());
        l.retire(OWNER, t).unwrap();
        assert!(l.is_physically_quiescent());
    }
    #[test]
    fn physical_suspend_completion_precedes_resume_and_cleanup() {
        let mut l = ledger(2);
        let a = l.admit_in_authenticated_turn(OWNER, None).unwrap();
        let b = l.admit_in_authenticated_turn(OWNER, None).unwrap();
        l.start_or_resume(OWNER, a).unwrap();
        let ticket = l.suspend(OWNER, a).unwrap();
        assert_eq!(l.stage(a), Some(TaskStage::Suspending));
        assert_eq!(l.start_or_resume(OWNER, b), Err(TaskError::ActorBusy));
        assert_eq!(l.resume_from_authenticated_wake(OWNER, a, ticket),
            Err(TaskError::InvalidWake));
        l.stop(OWNER).unwrap();
        assert_eq!(l.cleanup_cancelled(OWNER, a), Err(TaskError::NotQuiescent));
        assert_eq!(l.retire(OWNER, a), Err(TaskError::NotQuiescent));
        let stale = TaskWakeTicket { generation: ticket.generation + 1, ..ticket };
        assert_eq!(l.confirm_suspended_turn_returned(OWNER, a, stale),
            Err(TaskError::InvalidWake));
        l.confirm_suspended_turn_returned(OWNER, a, ticket).unwrap();
        assert_eq!(l.confirm_suspended_turn_returned(OWNER, a, ticket),
            Err(TaskError::InvalidWake));
        assert_eq!(l.resume_from_authenticated_wake(OWNER, a, ticket),
            Err(TaskError::Stopped));
        l.cleanup_cancelled(OWNER, a).unwrap();
        l.retire(OWNER, a).unwrap();
        l.cleanup_cancelled(OWNER, b).unwrap();
        l.retire(OWNER, b).unwrap();
        assert!(l.is_physically_quiescent());
    }
    #[test]
    fn concurrent_logical_tasks_never_run_mutable_actor_turns_together() {
        let mut l = ledger(2);
        let a = l.admit_in_authenticated_turn(OWNER, None).unwrap();
        let b = l.admit_in_authenticated_turn(OWNER, None).unwrap();
        l.start_or_resume(OWNER, a).unwrap();
        assert_eq!(l.start_or_resume(OWNER, b), Err(TaskError::ActorBusy));
        let ticket = l.suspend(OWNER, a).unwrap();
        assert_eq!(l.start_or_resume(OWNER, b), Err(TaskError::ActorBusy));
        assert_eq!(l.resume_from_authenticated_wake(OWNER, a, ticket),
            Err(TaskError::InvalidWake));
        l.confirm_suspended_turn_returned(OWNER, a, ticket).unwrap();
        l.start_or_resume(OWNER, b).unwrap();
        assert_eq!(l.resume_from_authenticated_wake(OWNER, a, ticket),
            Err(TaskError::ActorBusy));
        l.complete_turn(OWNER, b).unwrap();
        l.retire(OWNER, b).unwrap();
        assert_eq!(l.start_or_resume(OWNER, a), Err(TaskError::WakeRequired));
        l.resume_from_authenticated_wake(OWNER, a, ticket).unwrap();
        l.complete_turn(OWNER, a).unwrap();
        l.retire(OWNER, a).unwrap();
        assert!(l.is_physically_quiescent());
    }

    #[test]
    fn invalid_parent_cannot_probe_capacity_or_consume_a_task_id() {
        let mut l = ledger(1);
        let parent = l.admit_in_authenticated_turn(OWNER, None).unwrap();
        l.start_or_resume(OWNER, parent).unwrap();

        // Even at full capacity, a guessed parent must fail on identity first.
        assert_eq!(
            l.admit_in_authenticated_turn(OWNER, Some(TaskId(u64::MAX))),
            Err(TaskError::ParentUnavailable)
        );
        // A real active parent may observe the capacity bound.
        assert_eq!(
            l.admit_in_authenticated_turn(OWNER, Some(parent)),
            Err(TaskError::Capacity)
        );
        assert_eq!(l.outstanding(), 1);

        l.complete_turn(OWNER, parent).unwrap();
        l.retire(OWNER, parent).unwrap();
        let next = l.admit_in_authenticated_turn(OWNER, None).unwrap();
        assert_eq!(next, TaskId(parent.0 + 1));
    }

    #[test]
    fn full_width_cleanup_lifo_blocks_retirement_and_replay() {
        let mut l = ledger(2);
        let task = l.admit_in_authenticated_turn(OWNER, None).unwrap();
        let other = l.admit_in_authenticated_turn(OWNER, None).unwrap();
        l.start_or_resume(OWNER, task).unwrap();
        assert_eq!(l.commit_cleanup(OWNER, task, 1), Err(TaskError::InvalidCleanup));
        for n in 0..64 { l.commit_cleanup(OWNER, task, n).unwrap(); }
        assert_eq!(l.commit_cleanup(OWNER, task, 64), Err(TaskError::InvalidCleanup));
        l.complete_turn(OWNER, task).unwrap();
        assert_eq!(l.stage(task), Some(TaskStage::CleanupReady));
        assert_eq!(l.retire(OWNER, task), Err(TaskError::NotQuiescent));
        let mut previous = None;
        for ordinal in (0..64).rev() {
            let receipt = l.claim_cleanup(OWNER, task).unwrap();
            assert_eq!(receipt.ordinal(), ordinal);
            assert_eq!(l.start_or_resume(OWNER, other), Err(TaskError::ActorBusy));
            assert_eq!(l.retire(OWNER, task), Err(TaskError::NotQuiescent));
            if let Some(old) = previous {
                assert_eq!(l.confirm_cleanup_turn_returned(OWNER, task, old), Err(TaskError::InvalidCleanup));
            }
            assert_eq!(l.confirm_cleanup_turn_returned(OWNER, other, receipt), Err(TaskError::InvalidCleanup));
            l.confirm_cleanup_turn_returned(OWNER, task, receipt).unwrap();
            assert_eq!(l.confirm_cleanup_turn_returned(OWNER, task, receipt), Err(TaskError::InvalidCleanup));
            previous = Some(receipt);
        }
        assert_eq!(l.stage(task), Some(TaskStage::Done));
        l.retire(OWNER, task).unwrap();
        l.start_or_resume(OWNER, other).unwrap();
        l.complete_turn(OWNER, other).unwrap();
        l.retire(OWNER, other).unwrap();
        assert!(l.is_physically_quiescent());
    }

    #[test]
    fn cancelled_suspension_needs_physical_return_and_cleanup_receipt() {
        let mut l = ledger(1);
        let task = l.admit_in_authenticated_turn(OWNER, None).unwrap();
        l.start_or_resume(OWNER, task).unwrap();
        l.commit_cleanup(OWNER, task, 0).unwrap();
        let wake = l.suspend(OWNER, task).unwrap();
        l.stop(OWNER).unwrap();
        assert_eq!(l.cleanup_cancelled(OWNER, task), Err(TaskError::NotQuiescent));
        l.confirm_suspended_turn_returned(OWNER, task, wake).unwrap();
        l.cleanup_cancelled(OWNER, task).unwrap();
        assert_eq!(l.resume_from_authenticated_wake(OWNER, task, wake), Err(TaskError::Stopped));
        assert_eq!(l.retire(OWNER, task), Err(TaskError::NotQuiescent));
        let receipt = l.claim_cleanup(OWNER, task).unwrap();
        l.confirm_cleanup_turn_returned(OWNER, task, receipt).unwrap();
        l.retire(OWNER, task).unwrap();
        assert!(l.is_physically_quiescent());
    }

    #[test]
    fn quarantined_cleanup_retains_debt_and_blocks_sibling_claim() {
        let mut l = ledger(2);
        let a = l.admit_in_authenticated_turn(OWNER, None).unwrap();
        let b = l.admit_in_authenticated_turn(OWNER, None).unwrap();
        for task in [a,b] {
            l.start_or_resume(OWNER, task).unwrap();
            l.commit_cleanup(OWNER, task, 0).unwrap();
            l.complete_turn(OWNER, task).unwrap();
        }
        let receipt = l.claim_cleanup(OWNER, a).unwrap();
        assert_eq!(l.claim_cleanup(OWNER, b), Err(TaskError::ActorBusy));
        l.quarantine_cleanup_turn(OWNER, a, receipt).unwrap();
        assert_eq!(l.stage(a), Some(TaskStage::Quarantined));
        assert_eq!(l.confirm_cleanup_turn_returned(OWNER, a, receipt), Err(TaskError::InvalidCleanup));
        assert_eq!(l.retire(OWNER, a), Err(TaskError::NotQuiescent));
        assert_eq!(l.claim_cleanup(OWNER, b), Err(TaskError::Quarantined));
        assert_eq!(l.admit_in_authenticated_turn(OWNER, None), Err(TaskError::Stopped));
        assert_eq!(l.outstanding(), 2);
        assert!(!l.is_physically_quiescent());
    }
}
