#![forbid(unsafe_code)]

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PromiseId(pub u64);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ValueId(pub u64);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CallableId(pub u64);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CapabilityId(pub u64);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContinuationId(pub u64);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CompartmentId(pub u64);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScriptId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResolverGate {
    Open,
    Used,
}

impl ResolverGate {
    // req: PROMISE-CLAIM-1, PROMISE-WORK-1
    pub fn claim(&mut self) -> bool {
        match self {
            Self::Open => {
                *self = Self::Used;
                true
            }
            Self::Used => false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Completion {
    Fulfill(ValueId),
    Reject(ValueId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReactionAction {
    Then {
        handler: Option<CallableId>,
        result: CapabilityId,
    },
    Resume(ContinuationId),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReactionBranch {
    pub compartment: CompartmentId,
    pub action: ReactionAction,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reaction {
    pub on_fulfilled: ReactionBranch,
    pub on_rejected: ReactionBranch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobKind {
    Reaction {
        action: ReactionAction,
        completion: Completion,
    },
    Thenable {
        promise: PromiseId,
        receiver: ValueId,
        method: CallableId,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Job {
    pub compartment: CompartmentId,
    pub active_script: Option<ScriptId>,
    pub kind: JobKind,
}

// req: PROMISE-JOB-1, PROMISE-WORK-1
fn reaction_job(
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordLimit {
    Reactions,
    Jobs,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Registration {
    Retain { index: u64, reaction: Reaction },
    Enqueue(Job),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromiseState {
    Pending { count: u64 },
    Settled(Completion),
}

impl PromiseState {
    // req: PROMISE-REGISTER-1, PROMISE-REGISTER-2, PROMISE-WORK-1
    pub fn register(
        &mut self,
        reaction: Reaction,
        active_script: Option<ScriptId>,
    ) -> Result<Registration, RecordLimit> {
        match self {
            Self::Pending { count } => {
                let index = *count;
                *count = index.checked_add(1).ok_or(RecordLimit::Reactions)?;
                Ok(Registration::Retain { index, reaction })
            }
            Self::Settled(completion) => Ok(Registration::Enqueue(reaction_job(
                reaction,
                *completion,
                active_script,
            ))),
        }
    }

    // req: PROMISE-SETTLE-1, PROMISE-WORK-1
    pub fn settle(
        &mut self,
        completion: Completion,
        active_script: Option<ScriptId>,
    ) -> Option<Fanout> {
        let Self::Pending { count } = *self else {
            return None;
        };
        *self = Self::Settled(completion);
        Some(Fanout {
            indices: 0..count,
            completion,
            active_script,
        })
    }
}

// req: PROMISE-FANOUT-1, PROMISE-WORK-1
pub struct Fanout {
    indices: core::ops::Range<u64>,
    completion: Completion,
    active_script: Option<ScriptId>,
}

impl Fanout {
    // req: PROMISE-FANOUT-1, PROMISE-WORK-1
    pub fn next_index(&self) -> Option<u64> {
        if self.indices.is_empty() {
            None
        } else {
            Some(self.indices.start)
        }
    }

    // req: PROMISE-FANOUT-1, PROMISE-JOB-1, PROMISE-WORK-1
    pub fn schedule_next(&mut self, reaction: Reaction) -> Option<Job> {
        self.indices.next()?;
        Some(reaction_job(reaction, self.completion, self.active_script))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JobWrite {
    pub index: u64,
    pub job: Job,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct JobQueue {
    pub head: u64,
    pub count: u64,
}

impl JobQueue {
    // req: PROMISE-ENQUEUE-1, PROMISE-WORK-1
    pub fn enqueue(&mut self, job: Job) -> Result<JobWrite, RecordLimit> {
        let count = self.count.checked_add(1).ok_or(RecordLimit::Jobs)?;
        let index = self.head.wrapping_add(self.count);
        self.count = count;
        Ok(JobWrite { index, job })
    }

    // req: PROMISE-POP-1, PROMISE-WORK-1
    pub fn pop_index(&mut self) -> Option<u64> {
        if self.count == 0 {
            return None;
        }
        let index = self.head;
        self.head = self.head.wrapping_add(1);
        self.count -= 1;
        Some(index)
    }
}
