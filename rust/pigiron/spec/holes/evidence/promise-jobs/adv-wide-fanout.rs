#![forbid(unsafe_code)]

use pigiron_promise_jobs::*;

const REACTION: Reaction = Reaction {
    on_fulfilled: ReactionBranch {
        compartment: CompartmentId(1),
        action: ReactionAction::Resume(ContinuationId(2)),
    },
    on_rejected: ReactionBranch {
        compartment: CompartmentId(3),
        action: ReactionAction::Resume(ContinuationId(4)),
    },
};

// check: PROMISE-SETTLE-1, PROMISE-FANOUT-1
#[test]
fn fanout_includes_the_first_index_past_the_low_word_limit() -> Result<(), &'static str> {
    let mut promise = PromiseState::Pending {
        count: (1 << 32) + 1,
    };
    let completion = Completion::Fulfill(ValueId(5));
    let mut fanout = promise
        .settle(completion, None)
        .ok_or("specgraph assertion")?;
    for _ in 0..u32::MAX {
        let _ = fanout.schedule_next(REACTION);
    }
    let job = Job {
        compartment: CompartmentId(1),
        active_script: None,
        kind: JobKind::Reaction {
            action: ReactionAction::Resume(ContinuationId(2)),
            completion,
        },
    };
    if fanout.next_index() == Some(u64::from(u32::MAX))
        && fanout.schedule_next(REACTION) == Some(job)
        && fanout.next_index() == Some(1 << 32)
        && fanout.schedule_next(REACTION) == Some(job)
        && fanout.next_index().is_none()
    {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}
