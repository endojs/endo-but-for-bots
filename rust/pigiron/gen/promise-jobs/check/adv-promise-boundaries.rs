#![forbid(unsafe_code)]

use pigiron_promise_jobs::*;

const REACTION: Reaction = Reaction {
    on_fulfilled: ReactionBranch {
        compartment: CompartmentId(8),
        action: ReactionAction::Resume(ContinuationId(13)),
    },
    on_rejected: ReactionBranch {
        compartment: CompartmentId(8),
        action: ReactionAction::Then {
            handler: Some(CallableId(0)),
            result: CapabilityId(21),
        },
    },
};

fn require(satisfied: bool) -> Result<(), &'static str> {
    if satisfied {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

// check: PROMISE-REGISTER-1
#[test]
fn registers_at_the_low_word_maximum() -> Result<(), &'static str> {
    let index = u64::from(u32::MAX);
    let mut promise = PromiseState::Pending { count: index };
    require(
        promise.register(REACTION, None)
            == Ok(Registration::Retain {
                index,
                reaction: REACTION,
            }),
    )?;
    require(promise == (PromiseState::Pending { count: index + 1 }))
}

// check: PROMISE-SETTLE-1
#[test]
fn retry_with_same_tag_cannot_replace_completion_value() -> Result<(), &'static str> {
    for (first, retry) in [
        (
            Completion::Fulfill(ValueId(3)),
            Completion::Fulfill(ValueId(5)),
        ),
        (
            Completion::Reject(ValueId(3)),
            Completion::Reject(ValueId(5)),
        ),
    ] {
        let mut promise = PromiseState::Pending { count: 0 };
        require(promise.settle(first, None).is_some())?;
        require(promise.settle(retry, Some(ScriptId(7))).is_none())?;
        require(promise == PromiseState::Settled(first))?;
    }
    Ok(())
}

// check: PROMISE-SETTLE-1, PROMISE-FANOUT-1
#[test]
fn a_zero_low_word_does_not_make_fanout_empty() -> Result<(), &'static str> {
    let mut promise = PromiseState::Pending { count: 1 << 32 };
    let completion = Completion::Fulfill(ValueId(3));
    let mut fanout = promise
        .settle(completion, None)
        .ok_or("specgraph assertion")?;
    require(promise == PromiseState::Settled(completion))?;
    let expected = Job {
        compartment: REACTION.on_fulfilled.compartment,
        active_script: None,
        kind: JobKind::Reaction {
            action: REACTION.on_fulfilled.action,
            completion,
        },
    };
    require(fanout.next_index() == Some(0))?;
    require(fanout.schedule_next(REACTION) == Some(expected))?;
    require(fanout.next_index() == Some(1))
}

// check: PROMISE-JOB-1, PROMISE-REGISTER-2, PROMISE-FANOUT-1
#[test]
fn shared_compartment_keeps_distinct_actions_and_zero_identities() -> Result<(), &'static str> {
    let completion = Completion::Reject(ValueId(15));
    let script = Some(ScriptId(0));
    let expected = Job {
        compartment: CompartmentId(8),
        active_script: script,
        kind: JobKind::Reaction {
            action: ReactionAction::Then {
                handler: Some(CallableId(0)),
                result: CapabilityId(21),
            },
            completion,
        },
    };
    let mut promise = PromiseState::Pending { count: 1 };
    let mut fanout = promise
        .settle(completion, script)
        .ok_or("specgraph assertion")?;
    require(fanout.schedule_next(REACTION) == Some(expected))?;
    require(promise.register(REACTION, script) == Ok(Registration::Enqueue(expected)))
}

// check: PROMISE-ENQUEUE-1
#[test]
fn thenable_enqueue_preserves_an_absent_script() -> Result<(), &'static str> {
    let mut queue = JobQueue { head: 8, count: 2 };
    let job = Job {
        compartment: CompartmentId(3),
        active_script: None,
        kind: JobKind::Thenable {
            promise: PromiseId(12),
            receiver: ValueId(13),
            method: CallableId(14),
        },
    };
    require(queue.enqueue(job) == Ok(JobWrite { index: 10, job }))
}
