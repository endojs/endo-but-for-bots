#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use pigiron_promise_jobs::*;

fn require(satisfied: bool) -> Result<(), &'static str> {
    if satisfied {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

const A: Reaction = Reaction {
    on_fulfilled: ReactionBranch {
        compartment: CompartmentId(1),
        action: ReactionAction::Then {
            handler: Some(CallableId(11)),
            result: CapabilityId(12),
        },
    },
    on_rejected: ReactionBranch {
        compartment: CompartmentId(2),
        action: ReactionAction::Resume(ContinuationId(21)),
    },
};
const B: Reaction = Reaction {
    on_fulfilled: ReactionBranch {
        compartment: CompartmentId(3),
        action: ReactionAction::Resume(ContinuationId(31)),
    },
    on_rejected: ReactionBranch {
        compartment: CompartmentId(4),
        action: ReactionAction::Then {
            handler: None,
            result: CapabilityId(42),
        },
    },
};
const F7: Completion = Completion::Fulfill(ValueId(7));
const R8: Completion = Completion::Reject(ValueId(8));
const S6: Option<ScriptId> = Some(ScriptId(6));
const S9: Option<ScriptId> = Some(ScriptId(9));
const MAX: u64 = u64::MAX;
const T: Job = Job {
    compartment: CompartmentId(5),
    active_script: S6,
    kind: JobKind::Thenable {
        promise: PromiseId(50),
        receiver: ValueId(51),
        method: CallableId(52),
    },
};

fn expected_job(
    reaction: Reaction,
    completion: Completion,
    active_script: Option<ScriptId>,
) -> Job {
    let branch = match completion {
        Completion::Fulfill(_) => reaction.on_fulfilled,
        Completion::Reject(_) => reaction.on_rejected,
    };
    Job {
        compartment: branch.compartment,
        active_script,
        kind: JobKind::Reaction {
            action: branch.action,
            completion,
        },
    }
}

// check: PROMISE-CLAIM-1
#[test]
fn resolving_pairs_have_independent_one_shot_gates() -> Result<(), &'static str> {
    let mut first = ResolverGate::Open;
    let mut second = ResolverGate::Open;
    require(first.claim() && first == ResolverGate::Used)?;
    require(!first.claim() && first == ResolverGate::Used)?;
    require(second.claim() && second == ResolverGate::Used)?;
    require(!second.claim() && second == ResolverGate::Used)?;
    Ok(())
}

// check: PROMISE-REGISTER-1
#[test]
fn pending_registration_retains_inputs_and_checks_capacity() -> Result<(), &'static str> {
    for (start, cases) in [
        (0, [Ok(0), Ok(1)]),
        (MAX - 1, [Ok(MAX - 1), Err(RecordLimit::Reactions)]),
    ] {
        let mut promise = PromiseState::Pending { count: start };
        for (reaction, expected) in [A, B].into_iter().zip(cases) {
            let count = match expected {
                Ok(index) => index + 1,
                Err(_) => MAX,
            };
            require(
                promise.register(reaction, S6)
                    == expected.map(|index| Registration::Retain { index, reaction })
                    && promise == (PromiseState::Pending { count }),
            )?;
        }
    }
    Ok(())
}

// check: PROMISE-REGISTER-2, PROMISE-JOB-1
#[test]
fn settled_registration_uses_current_script() -> Result<(), &'static str> {
    for (reaction, completion, script) in [(A, F7, S9), (B, R8, None)] {
        let before = PromiseState::Settled(completion);
        let mut promise = before;
        require(
            promise.register(reaction, script)
                == Ok(Registration::Enqueue(expected_job(
                    reaction, completion, script,
                )))
                && promise == before,
        )?;
    }
    Ok(())
}

// check: PROMISE-SETTLE-1, PROMISE-FANOUT-1
#[test]
fn empty_settlement_is_final_and_has_an_exhausted_cursor() -> Result<(), &'static str> {
    let mut promise = PromiseState::Pending { count: 0 };
    let mut fanout = promise.settle(R8, None).ok_or("specgraph assertion")?;
    require(promise == PromiseState::Settled(R8))?;
    require(promise.settle(F7, S9).is_none() && promise == PromiseState::Settled(R8))?;
    for _ in 0..2 {
        require(fanout.next_index().is_none() && fanout.schedule_next(A).is_none())?;
    }
    Ok(())
}

// check: PROMISE-REGISTER-1, PROMISE-SETTLE-1, PROMISE-FANOUT-1, PROMISE-JOB-1
#[test]
fn rejection_fanout_uses_registration_order_and_settlement_script() -> Result<(), &'static str> {
    let mut promise = PromiseState::Pending { count: 0 };
    let mut retained = BTreeMap::new();
    for (index, reaction) in [(0, A), (1, B)] {
        retain(&mut promise, &mut retained, index, reaction, S6)?;
    }
    let mut fanout = promise.settle(R8, S9).ok_or("specgraph assertion")?;
    for (index, reaction) in [(0, A), (1, B)] {
        require(fanout.next_index() == Some(index) && fanout.next_index() == Some(index))?;
        require(
            fanout.schedule_next(retained.remove(&index).ok_or("missing retained fixture")?)
                == Some(expected_job(reaction, R8, S9)),
        )?;
    }
    require(promise == PromiseState::Settled(R8))?;
    for _ in 0..2 {
        require(fanout.next_index().is_none() && fanout.schedule_next(B).is_none())?;
    }
    Ok(())
}

// check: PROMISE-ENQUEUE-1, PROMISE-POP-1
#[test]
fn queue_wraps_at_the_unsigned_limit_and_rejects_a_full_enqueue() -> Result<(), &'static str> {
    let mut queue = JobQueue {
        head: MAX,
        count: 0,
    };
    require(
        queue.pop_index().is_none()
            && queue
                == (JobQueue {
                    head: MAX,
                    count: 0,
                }),
    )?;
    for (index, job, count) in [(MAX, T, 1), (0, expected_job(A, F7, S9), 2)] {
        require(queue.enqueue(job) == Ok(JobWrite { index, job }))?;
        require(queue == (JobQueue { head: MAX, count }))?;
    }
    for (index, head, count) in [(Some(MAX), 0, 1), (Some(0), 1, 0), (None, 1, 0)] {
        require(queue.pop_index() == index && queue == (JobQueue { head, count }))?;
    }
    let full = JobQueue {
        head: 7,
        count: MAX,
    };
    queue = full;
    require(queue.enqueue(T) == Err(RecordLimit::Jobs) && queue == full)
}

fn retain(
    promise: &mut PromiseState,
    retained: &mut BTreeMap<u64, Reaction>,
    expected_index: u64,
    reaction: Reaction,
    script: Option<ScriptId>,
) -> Result<(), &'static str> {
    match promise.register(reaction, script) {
        Ok(Registration::Retain {
            index,
            reaction: stored,
        }) if index == expected_index && stored == reaction => {
            retained.insert(index, stored);
            Ok(())
        }
        _ => Err("specgraph assertion"),
    }
}

fn enqueue_record(
    queue: &mut JobQueue,
    jobs: &mut BTreeMap<u64, Job>,
    expected_index: u64,
    job: Job,
) -> Result<(), &'static str> {
    let write = queue.enqueue(job).map_err(|_| "specgraph assertion")?;
    require(
        write
            == (JobWrite {
                index: expected_index,
                job,
            }),
    )?;
    jobs.insert(write.index, write.job);
    Ok(())
}

fn pop_record(
    queue: &mut JobQueue,
    jobs: &mut BTreeMap<u64, Job>,
    index: u64,
    job: Job,
) -> Result<(), &'static str> {
    require(queue.pop_index() == Some(index))?;
    require(jobs.remove(&index) == Some(job))
}

// check: PROMISE-CLAIM-1, PROMISE-REGISTER-1, PROMISE-REGISTER-2, PROMISE-SETTLE-1, PROMISE-FANOUT-1, PROMISE-JOB-1, PROMISE-ENQUEUE-1, PROMISE-POP-1
#[test]
fn restored_promise_drains_fanout_before_late_job() -> Result<(), &'static str> {
    let mut promise = PromiseState::Pending { count: 0 };
    let mut reactions = BTreeMap::new();
    retain(&mut promise, &mut reactions, 0, A, S6)?;
    retain(&mut promise, &mut reactions, 1, B, S6)?;
    let gate = ResolverGate::Open;
    let queue = JobQueue { head: 0, count: 0 };

    let restored = (promise, reactions.clone(), gate, queue);
    for (mut promise, mut reactions, mut gate, mut queue) in
        [(promise, reactions, gate, queue), restored]
    {
        let mut jobs = BTreeMap::new();
        require(gate.claim() && !gate.claim())?;
        require(promise == (PromiseState::Pending { count: 2 }))?;
        require(queue.pop_index().is_none())?;
        enqueue_record(&mut queue, &mut jobs, 0, T)?;
        require(promise == (PromiseState::Pending { count: 2 }) && queue.count == 1)?;
        pop_record(&mut queue, &mut jobs, 0, T)?;

        let mut pair = ResolverGate::Open;
        require(pair.claim())?;
        let mut fanout = promise.settle(F7, S9).ok_or("specgraph assertion")?;
        require(!pair.claim() && pair == ResolverGate::Used)?;
        for (index, expected) in [(0, A), (1, B)] {
            require(fanout.next_index() == Some(index))?;
            let reaction = reactions.remove(&index).ok_or("missing retained fixture")?;
            let job = fanout
                .schedule_next(reaction)
                .ok_or("specgraph assertion")?;
            require(job == expected_job(expected, F7, S9))?;
            enqueue_record(&mut queue, &mut jobs, index + 1, job)?;
        }
        require(fanout.next_index().is_none() && reactions.is_empty())?;
        let Ok(Registration::Enqueue(job)) = promise.register(A, None) else {
            return Err("specgraph assertion");
        };
        enqueue_record(&mut queue, &mut jobs, 3, job)?;
        for (index, reaction, script) in [(1, A, S9), (2, B, S9), (3, A, None)] {
            pop_record(
                &mut queue,
                &mut jobs,
                index,
                expected_job(reaction, F7, script),
            )?;
        }
        require(queue == (JobQueue { head: 4, count: 0 }) && jobs.is_empty())?;
        require(promise == PromiseState::Settled(F7))?;
    }
    Ok(())
}

// check: PROMISE-CLAIM-1, PROMISE-REGISTER-1, PROMISE-SETTLE-1, PROMISE-FANOUT-1, PROMISE-JOB-1, PROMISE-ENQUEUE-1, PROMISE-POP-1
#[test]
fn checkpoint_keeps_an_uncalled_thenable_pair_open() -> Result<(), &'static str> {
    let mut promise = PromiseState::Pending { count: 0 };
    let mut reactions = BTreeMap::new();
    let mut jobs = BTreeMap::new();
    let mut original = ResolverGate::Open;
    let mut queue = JobQueue { head: 0, count: 0 };
    retain(&mut promise, &mut reactions, 0, B, None)?;
    require(original.claim())?;
    enqueue_record(&mut queue, &mut jobs, 0, T)?;
    pop_record(&mut queue, &mut jobs, 0, T)?;

    let pair = ResolverGate::Open;
    let (mut promise, mut reactions, mut original, mut pair, mut queue) =
        (promise, reactions.clone(), original, pair, queue);
    require(promise == (PromiseState::Pending { count: 1 }))?;
    require(queue == (JobQueue { head: 1, count: 0 }) && queue.pop_index().is_none())?;
    require(!original.claim() && pair.claim())?;
    let mut fanout = promise.settle(R8, None).ok_or("specgraph assertion")?;
    require(fanout.next_index() == Some(0))?;
    let job = fanout
        .schedule_next(reactions.remove(&0).ok_or("missing retained fixture")?)
        .ok_or("specgraph assertion")?;
    require(job == expected_job(B, R8, None) && fanout.next_index().is_none())?;
    enqueue_record(&mut queue, &mut jobs, 1, job)?;
    pop_record(&mut queue, &mut jobs, 1, job)?;
    require(promise == PromiseState::Settled(R8) && queue == (JobQueue { head: 2, count: 0 }))
}

// check: PROMISE-WORK-1, PROMISE-SETTLE-1, PROMISE-FANOUT-1
#[test]
fn huge_settlement_and_one_step_need_only_one_reaction_record() -> Result<(), &'static str> {
    for (count, remaining) in [(1, None), (MAX, Some(1))] {
        let mut promise = PromiseState::Pending { count };
        let mut fanout = promise.settle(F7, S9).ok_or("specgraph assertion")?;
        require(promise == PromiseState::Settled(F7) && fanout.next_index() == Some(0))?;
        require(fanout.schedule_next(A) == Some(expected_job(A, F7, S9)))?;
        require(fanout.next_index() == remaining)?;
    }
    Ok(())
}

fn random(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

fn random_branch(seed: &mut u64) -> ReactionBranch {
    let compartment = CompartmentId(random(seed));
    let id = random(seed);
    let action = match random(seed) % 3 {
        0 => ReactionAction::Resume(ContinuationId(id)),
        1 => ReactionAction::Then {
            handler: None,
            result: CapabilityId(id),
        },
        _ => ReactionAction::Then {
            handler: Some(CallableId(random(seed))),
            result: CapabilityId(id),
        },
    };
    ReactionBranch {
        compartment,
        action,
    }
}

fn random_reaction(seed: &mut u64) -> Reaction {
    Reaction {
        on_fulfilled: random_branch(seed),
        on_rejected: random_branch(seed),
    }
}

// check: PROMISE-REGISTER-1, PROMISE-REGISTER-2, PROMISE-SETTLE-1, PROMISE-FANOUT-1, PROMISE-JOB-1
#[test]
fn random_reaction_histories_match_the_indexed_record_model() -> Result<(), &'static str> {
    let mut seed = 0x6478_42d7_377d_2a83;
    for _ in 0..256 {
        let count = random(&mut seed) % 17;
        let reactions: Vec<_> = (0..count).map(|_| random_reaction(&mut seed)).collect();
        let value = ValueId(random(&mut seed));
        let (completion, retry) = if random(&mut seed) % 2 == 0 {
            (Completion::Fulfill(value), Completion::Reject(value))
        } else {
            (Completion::Reject(value), Completion::Fulfill(value))
        };
        let (early_script, late_script) = if random(&mut seed) % 2 == 0 {
            (Some(ScriptId(random(&mut seed))), None)
        } else {
            (None, Some(ScriptId(random(&mut seed))))
        };
        let mut promise = PromiseState::Pending { count: 0 };
        for (index, reaction) in (0..).zip(reactions.iter().copied()) {
            require(
                promise.register(reaction, late_script)
                    == Ok(Registration::Retain { index, reaction }),
            )?;
            require(promise == (PromiseState::Pending { count: index + 1 }))?;
        }
        let mut fanout = promise
            .settle(completion, early_script)
            .ok_or("specgraph assertion")?;
        require(promise == PromiseState::Settled(completion))?;
        for (index, reaction) in (0..).zip(reactions) {
            require(fanout.next_index() == Some(index))?;
            require(
                fanout.schedule_next(reaction)
                    == Some(expected_job(reaction, completion, early_script)),
            )?;
        }
        require(fanout.next_index().is_none() && fanout.schedule_next(A).is_none())?;
        require(promise.settle(retry, late_script).is_none())?;
        let late = random_reaction(&mut seed);
        require(
            promise.register(late, late_script)
                == Ok(Registration::Enqueue(expected_job(
                    late,
                    completion,
                    late_script,
                ))),
        )?;
        require(promise == PromiseState::Settled(completion))?;
    }
    Ok(())
}

// check: PROMISE-ENQUEUE-1, PROMISE-POP-1
#[test]
fn random_queue_transitions_match_a_wide_index_model() -> Result<(), &'static str> {
    const RING: u128 = 1 << 64;
    let mut seed = 0xa617_3f82_096d_7465;
    let counts = [0, 1, 2, 1 << 63, MAX - 2, MAX - 1, MAX];
    let heads = [0, 1, 1 << 63, MAX - 2, MAX - 1, MAX];
    for start_head in heads
        .into_iter()
        .chain((0..16).map(|_| random(&mut seed)).collect::<Vec<_>>())
    {
        for start_count in counts {
            let mut queue = JobQueue {
                head: start_head,
                count: start_count,
            };
            let mut origin = u128::from(start_head);
            let mut end = origin + u128::from(start_count);
            for _ in 0..128 {
                if random(&mut seed) % 2 == 0 {
                    let reaction = random_reaction(&mut seed);
                    let job = expected_job(
                        reaction,
                        Completion::Reject(ValueId(random(&mut seed))),
                        None,
                    );
                    let expected = if end - origin == RING - 1 {
                        Err(RecordLimit::Jobs)
                    } else {
                        let index = (end % RING) as u64;
                        end += 1;
                        Ok(JobWrite { index, job })
                    };
                    require(queue.enqueue(job) == expected)?;
                } else {
                    let expected = if origin == end {
                        None
                    } else {
                        let index = (origin % RING) as u64;
                        origin += 1;
                        Some(index)
                    };
                    require(queue.pop_index() == expected)?;
                }
                require(
                    queue
                        == (JobQueue {
                            head: (origin % RING) as u64,
                            count: (end - origin) as u64,
                        }),
                )?;
            }
        }
    }
    Ok(())
}
