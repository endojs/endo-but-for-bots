#![forbid(unsafe_code)]

use pigiron_promise_jobs::*;

const IDENTITIES: [u64; 5] = [0, 1, u32::MAX as u64, (u32::MAX as u64) + 1, u64::MAX];

fn require(satisfied: bool) -> Result<(), &'static str> {
    if satisfied {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}

fn scripts() -> impl Iterator<Item = Option<ScriptId>> {
    core::iter::once(None).chain(IDENTITIES.into_iter().map(|id| Some(ScriptId(id))))
}

fn handlers() -> impl Iterator<Item = Option<CallableId>> {
    core::iter::once(None).chain(IDENTITIES.into_iter().map(|id| Some(CallableId(id))))
}

fn branches() -> Vec<ReactionBranch> {
    let mut branches = Vec::new();
    for compartment in IDENTITIES.map(CompartmentId) {
        for id in IDENTITIES {
            branches.push(ReactionBranch {
                compartment,
                action: ReactionAction::Resume(ContinuationId(id)),
            });
            for handler in handlers() {
                branches.push(ReactionBranch {
                    compartment,
                    action: ReactionAction::Then {
                        handler,
                        result: CapabilityId(id),
                    },
                });
            }
        }
    }
    branches
}

// check: PROMISE-REGISTER-1
#[test]
fn retains_each_pair_of_branch_records_verbatim() -> Result<(), &'static str> {
    let branches = branches();
    for &on_fulfilled in &branches {
        for &on_rejected in &branches {
            let reaction = Reaction {
                on_fulfilled,
                on_rejected,
            };
            for script in scripts() {
                let mut promise = PromiseState::Pending { count: 0 };
                require(
                    promise.register(reaction, script)
                        == Ok(Registration::Retain { index: 0, reaction }),
                )?;
            }
        }
    }
    Ok(())
}

// check: PROMISE-SETTLE-1, PROMISE-FANOUT-1, PROMISE-REGISTER-2, PROMISE-JOB-1, PROMISE-ENQUEUE-1
#[test]
fn reaction_jobs_preserve_independent_completion_branch_and_script_fields() -> Result<(), &'static str> {
    let branches = branches();
    for &selected in &branches {
        for &other in &branches {
            for value in IDENTITIES.map(ValueId) {
                for completion in [Completion::Fulfill(value), Completion::Reject(value)] {
                    let reaction = match completion {
                        Completion::Fulfill(_) => Reaction {
                            on_fulfilled: selected,
                            on_rejected: other,
                        },
                        Completion::Reject(_) => Reaction {
                            on_fulfilled: other,
                            on_rejected: selected,
                        },
                    };
                    for active_script in scripts() {
                        let job = Job {
                            compartment: selected.compartment,
                            active_script,
                            kind: JobKind::Reaction {
                                action: selected.action,
                                completion,
                            },
                        };
                        let mut promise = PromiseState::Pending { count: 1 };
                        let mut fanout = promise
                            .settle(completion, active_script)
                            .ok_or("specgraph assertion")?;
                        require(promise == PromiseState::Settled(completion))?;
                        require(fanout.schedule_next(reaction) == Some(job))?;
                        require(
                            promise.register(reaction, active_script)
                                == Ok(Registration::Enqueue(job)),
                        )?;

                        let mut queue = JobQueue { head: 0, count: 0 };
                        require(queue.enqueue(job) == Ok(JobWrite { index: 0, job }))?;
                    }
                }
            }
        }
    }
    Ok(())
}

// check: PROMISE-ENQUEUE-1
#[test]
fn thenable_jobs_preserve_independent_method_promise_receiver_and_script_fields() -> Result<(), &'static str> {
    for compartment in IDENTITIES.map(CompartmentId) {
        for promise in IDENTITIES.map(PromiseId) {
            for receiver in IDENTITIES.map(ValueId) {
                for method in IDENTITIES.map(CallableId) {
                    for active_script in scripts() {
                        let job = Job {
                            compartment,
                            active_script,
                            kind: JobKind::Thenable {
                                promise,
                                receiver,
                                method,
                            },
                        };
                        let mut queue = JobQueue { head: 0, count: 0 };
                        require(queue.enqueue(job) == Ok(JobWrite { index: 0, job }))?;
                    }
                }
            }
        }
    }
    Ok(())
}
