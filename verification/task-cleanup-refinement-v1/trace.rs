//! Cross-backend host ledger trace driver. No guest scheduler or allocator.
#[path = "../../inputs/rs/src/actor_task_lifecycle.rs"]
mod actor_task_lifecycle;
use actor_task_lifecycle::{ActorIncarnation,ActorTaskLedger,TaskStage,TaskCleanupReceipt};
use std::io::{self,BufRead,Write};
const OWNER:ActorIncarnation=ActorIncarnation{id:7,generation:11};
fn stage(s:Option<TaskStage>)->&'static str {
    match s {
        None=>"-",Some(TaskStage::Ready)=>"ready",Some(TaskStage::Running)=>"running",
        Some(TaskStage::Suspending)=>"suspending",Some(TaskStage::Suspended)=>"suspended",
        Some(TaskStage::CleanupReady)=>"cleanup-ready",Some(TaskStage::Cleaning)=>"cleaning",
        Some(TaskStage::Quarantined)=>"quarantined",Some(TaskStage::Done)=>"done",
    }
}
fn main()->io::Result<()> {
    let stdout=io::stdout(); let mut out=io::BufWriter::new(stdout.lock());
    for (case,line) in io::stdin().lock().lines().enumerate() {
        let line=line?;
        let mut a=line.split_whitespace().map(|s|s.parse::<u8>().expect("numeric corpus"));
        let counts=[a.next().expect("count A"),a.next().expect("count B")];
        let mut l=ActorTaskLedger::new(OWNER,2).unwrap();
        let ids=[l.admit_in_authenticated_turn(OWNER,None).unwrap(),l.admit_in_authenticated_turn(OWNER,None).unwrap()];
        for i in 0..2 {l.start_or_resume(OWNER,ids[i]).unwrap();for n in 0..counts[i] {l.commit_cleanup(OWNER,ids[i],n).unwrap();}l.complete_turn(OWNER,ids[i]).unwrap();}
        let mut last:[Option<TaskCleanupReceipt>;2]=[None,None];
        let mut first=last;
        for (step,op) in a.enumerate() {
            let i=usize::from(op%2); let id=ids[i];
            let res=match op {
                0|1=>match l.claim_cleanup(OWNER,id) {
                    Ok(t)=>{last[i]=Some(t);if first[i].is_none(){first[i]=Some(t);}format!("o{}",t.ordinal())},
                    Err(_)=>"deny".into(),
                },
                2|3=>last[i].map(|t|l.confirm_cleanup_turn_returned(OWNER,id,t)).map_or("deny",|v|if v.is_ok(){"ok"}else{"deny"}).into(),
                4|5=>last[1-i].map(|t|l.confirm_cleanup_turn_returned(OWNER,id,t)).map_or("deny",|v|if v.is_ok(){"ok"}else{"deny"}).into(),
                6|7=>if l.request_cancel(OWNER,id).is_ok(){"ok"}else{"deny"}.into(),
                8|9=>if l.retire(OWNER,id).is_ok(){"ok"}else{"deny"}.into(),
                10|11=>last[i].map(|t|l.quarantine_cleanup_turn(OWNER,id,t)).map_or("deny",|v|if v.is_ok(){"ok"}else{"deny"}).into(),
                12=>if l.stop(OWNER).is_ok(){"ok"}else{"deny"}.into(),
                13|14=>{let j=usize::from(op-13);first[j].map(|t|l.confirm_cleanup_turn_returned(OWNER,ids[j],t)).map_or("deny",|v|if v.is_ok(){"ok"}else{"deny"}).into()},
                15|16=>{let j=usize::from(op-15);if l.start_or_resume(OWNER,ids[j]).is_ok(){"ok"}else{"deny"}.into()},
                _=>panic!("invalid operation")
            };
            let c=|j:usize|l.is_cancel_requested(ids[j]).map_or("-",|v|if v{"1"}else{"0"});
            writeln!(out,"{case}:{step}:{op}:{res}:{}:{}:{}:{}:{}:{}",stage(l.stage(ids[0])),c(0),stage(l.stage(ids[1])),c(1),l.outstanding(),u8::from(l.is_physically_quiescent()))?;
        }
    }
    out.flush()
}
