#![forbid(unsafe_code)]

use pigiron_promise_jobs::*;

const REACTION: Reaction = Reaction {
    on_fulfilled: ReactionBranch {
        compartment: CompartmentId(1),
        action: ReactionAction::Resume(ContinuationId(2)),
    },
    on_rejected: ReactionBranch {
        compartment: CompartmentId(1),
        action: ReactionAction::Resume(ContinuationId(3)),
    },
};

const REJECTION: Completion = Completion::Reject(ValueId(4));

fn require(satisfied: bool) -> Result<(), &'static str> {
    if satisfied {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

// check: PROMISE-SETTLE-1
#[test]
fn identical_settlement_retry_returns_no_fanout() -> Result<(), &'static str> {
    let mut promise = PromiseState::Pending { count: 0 };
    require(promise.settle(REJECTION, None).is_some())?;
    require(promise.settle(REJECTION, None).is_none())?;
    require(promise == PromiseState::Settled(REJECTION))
}

// check: PROMISE-ENQUEUE-1, PROMISE-POP-1
#[test]
fn queue_crosses_the_low_word_capacity_boundary() -> Result<(), &'static str> {
    let mut queue = JobQueue {
        head: 1,
        count: u64::from(u32::MAX),
    };
    let job = Job {
        compartment: CompartmentId(1),
        active_script: None,
        kind: JobKind::Reaction {
            action: REACTION.on_rejected.action,
            completion: REJECTION,
        },
    };
    require(
        queue.enqueue(job)
            == Ok(JobWrite {
                index: 1 << 32,
                job,
            }),
    )?;
    require(
        queue
            == JobQueue {
                head: 1,
                count: 1 << 32,
            },
    )?;
    require(queue.pop_index() == Some(1))?;
    require(
        queue
            == JobQueue {
                head: 2,
                count: u64::from(u32::MAX),
            },
    )
}

// check: PROMISE-ENQUEUE-1
#[test]
fn enqueue_preserves_script_on_both_job_kinds() -> Result<(), &'static str> {
    let mut queue = JobQueue { head: 0, count: 0 };
    for kind in [
        JobKind::Reaction {
            action: REACTION.on_rejected.action,
            completion: REJECTION,
        },
        JobKind::Thenable {
            promise: PromiseId(5),
            receiver: ValueId(6),
            method: CallableId(7),
        },
    ] {
        for script in [0, 1 << 32] {
            let index = queue.count;
            let job = Job {
                compartment: CompartmentId(1),
                active_script: Some(ScriptId(script)),
                kind,
            };
            require(queue.enqueue(job) == Ok(JobWrite { index, job }))?;
        }
    }
    Ok(())
}

// check: PROMISE-REGISTER-1
#[test]
fn retain_same_compartment_branches_at_wide_boundary() -> Result<(), &'static str> {
    let index = u64::from(u32::MAX) - 1;
    let mut promise = PromiseState::Pending { count: index };
    require(
        promise.register(REACTION, None)
            == Ok(Registration::Retain {
                index,
                reaction: REACTION,
            }),
    )?;
    require(promise == PromiseState::Pending { count: index + 1 })
}
