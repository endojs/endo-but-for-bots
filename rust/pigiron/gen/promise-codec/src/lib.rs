#![forbid(unsafe_code)]

use pigiron_promise_jobs::{
    CallableId, CapabilityId, CompartmentId, Completion, ContinuationId, Job, JobKind, JobQueue,
    PromiseId, PromiseState, Reaction, ReactionAction, ReactionBranch, ResolverGate, ScriptId,
    ValueId,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResolverGateId(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DecodeError {
    Truncated,
    InvalidTag,
    TrailingBytes,
}

// req: PROMISE-CODEC-WORK-1
pub struct RecordBytes {
    bytes: [u8; 52],
    len: usize,
}

impl RecordBytes {
    fn new() -> Self {
        Self {
            bytes: [0; 52],
            len: 0,
        }
    }

    // req: PROMISE-CODEC-DECODE-1
    pub fn as_slice(&self) -> &[u8] {
        &self.bytes[..self.len]
    }

    fn push(&mut self, bytes: &[u8]) {
        let end = self.len + bytes.len();
        self.bytes[self.len..end].copy_from_slice(bytes);
        self.len = end;
    }

    fn tag(&mut self, tag: u8) {
        self.push(&[tag]);
    }

    // req: PROMISE-CODEC-KEY-1
    fn word(&mut self, word: u64) {
        self.push(&word.to_be_bytes());
    }

    // req: PROMISE-CODEC-REACTION-1
    fn optional_word(&mut self, word: Option<u64>) {
        match word {
            None => self.tag(0),
            Some(word) => {
                self.tag(1);
                self.word(word);
            }
        }
    }
}

// req: PROMISE-CODEC-DECODE-1, PROMISE-CODEC-WORK-1
struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N], DecodeError> {
        let (field, rest) = self.0.split_first_chunk().ok_or(DecodeError::Truncated)?;
        self.0 = rest;
        Ok(*field)
    }

    fn tag(&mut self) -> Result<u8, DecodeError> {
        Ok(self.take::<1>()?[0])
    }

    // req: PROMISE-CODEC-KEY-1
    fn word(&mut self) -> Result<u64, DecodeError> {
        Ok(u64::from_be_bytes(self.take()?))
    }

    // req: PROMISE-CODEC-REACTION-1
    fn optional_word(&mut self) -> Result<Option<u64>, DecodeError> {
        match self.tag()? {
            0 => Ok(None),
            1 => Ok(Some(self.word()?)),
            _ => Err(DecodeError::InvalidTag),
        }
    }

    fn finish<T>(self, record: T) -> Result<T, DecodeError> {
        if self.0.is_empty() {
            Ok(record)
        } else {
            Err(DecodeError::TrailingBytes)
        }
    }
}

// req: PROMISE-CODEC-KEY-1, PROMISE-CODEC-WORK-1
fn key<const N: usize>(selector: u8, fields: &[u64]) -> [u8; N] {
    let mut bytes = [0; N];
    bytes[..8].copy_from_slice(b"promise/");
    bytes[8] = selector;
    for (field, dest) in fields.iter().zip(bytes[9..].chunks_exact_mut(8)) {
        dest.copy_from_slice(&field.to_be_bytes());
    }
    bytes
}

// req: PROMISE-CODEC-KEY-1
pub fn promise_state_key(promise: PromiseId) -> [u8; 17] {
    key(1, &[promise.0])
}

// req: PROMISE-CODEC-KEY-1
pub fn resolver_gate_key(gate: ResolverGateId) -> [u8; 17] {
    key(2, &[gate.0])
}

// req: PROMISE-CODEC-KEY-1
pub fn reaction_key(promise: PromiseId, index: u64) -> [u8; 25] {
    key(3, &[promise.0, index])
}

// req: PROMISE-CODEC-KEY-1
pub fn job_key(index: u64) -> [u8; 17] {
    key(4, &[index])
}

// req: PROMISE-CODEC-KEY-1
pub fn job_queue_key() -> [u8; 9] {
    key(5, &[])
}

// req: PROMISE-CODEC-STATE-1, PROMISE-CODEC-QUEUE-1
pub fn encode_promise_state(state: PromiseState) -> RecordBytes {
    let mut bytes = RecordBytes::new();
    let (tag, word) = match state {
        PromiseState::Pending { count } => (0, count),
        PromiseState::Settled(Completion::Fulfill(value)) => (1, value.0),
        PromiseState::Settled(Completion::Reject(value)) => (2, value.0),
    };
    bytes.tag(tag);
    bytes.word(word);
    bytes
}

// req: PROMISE-CODEC-STATE-1
pub fn decode_promise_state(bytes: &[u8]) -> Result<PromiseState, DecodeError> {
    let mut reader = Reader(bytes);
    let state = match reader.tag()? {
        0 => PromiseState::Pending {
            count: reader.word()?,
        },
        1 => PromiseState::Settled(Completion::Fulfill(ValueId(reader.word()?))),
        2 => PromiseState::Settled(Completion::Reject(ValueId(reader.word()?))),
        _ => return Err(DecodeError::InvalidTag),
    };
    reader.finish(state)
}

// req: PROMISE-CODEC-STATE-1
pub fn encode_resolver_gate(gate: ResolverGate) -> RecordBytes {
    let mut bytes = RecordBytes::new();
    bytes.tag(match gate {
        ResolverGate::Open => 0,
        ResolverGate::Used => 1,
    });
    bytes
}

// req: PROMISE-CODEC-STATE-1
pub fn decode_resolver_gate(bytes: &[u8]) -> Result<ResolverGate, DecodeError> {
    let mut reader = Reader(bytes);
    let gate = match reader.tag()? {
        0 => ResolverGate::Open,
        1 => ResolverGate::Used,
        _ => return Err(DecodeError::InvalidTag),
    };
    reader.finish(gate)
}

// req: PROMISE-CODEC-REACTION-1
fn write_action(bytes: &mut RecordBytes, action: ReactionAction) {
    match action {
        ReactionAction::Then { handler, result } => {
            bytes.tag(0);
            bytes.optional_word(handler.map(|id| id.0));
            bytes.word(result.0);
        }
        ReactionAction::Resume(continuation) => {
            bytes.tag(1);
            bytes.word(continuation.0);
        }
    }
}

// req: PROMISE-CODEC-REACTION-1
fn read_action(reader: &mut Reader<'_>) -> Result<ReactionAction, DecodeError> {
    match reader.tag()? {
        0 => Ok(ReactionAction::Then {
            handler: reader.optional_word()?.map(CallableId),
            result: CapabilityId(reader.word()?),
        }),
        1 => Ok(ReactionAction::Resume(ContinuationId(reader.word()?))),
        _ => Err(DecodeError::InvalidTag),
    }
}

// req: PROMISE-CODEC-REACTION-1
pub fn encode_reaction(reaction: Reaction) -> RecordBytes {
    let mut bytes = RecordBytes::new();
    for branch in [reaction.on_fulfilled, reaction.on_rejected] {
        bytes.word(branch.compartment.0);
        write_action(&mut bytes, branch.action);
    }
    bytes
}

// req: PROMISE-CODEC-REACTION-1
fn read_branch(reader: &mut Reader<'_>) -> Result<ReactionBranch, DecodeError> {
    Ok(ReactionBranch {
        compartment: CompartmentId(reader.word()?),
        action: read_action(reader)?,
    })
}

// req: PROMISE-CODEC-REACTION-1
pub fn decode_reaction(bytes: &[u8]) -> Result<Reaction, DecodeError> {
    let mut reader = Reader(bytes);
    let reaction = Reaction {
        on_fulfilled: read_branch(&mut reader)?,
        on_rejected: read_branch(&mut reader)?,
    };
    reader.finish(reaction)
}

// req: PROMISE-CODEC-JOB-1
pub fn encode_job(job: Job) -> RecordBytes {
    let mut bytes = RecordBytes::new();
    bytes.tag(match job.kind {
        JobKind::Reaction { .. } => 0,
        JobKind::Thenable { .. } => 1,
    });
    bytes.word(job.compartment.0);
    bytes.optional_word(job.active_script.map(|id| id.0));
    match job.kind {
        JobKind::Reaction { action, completion } => {
            write_action(&mut bytes, action);
            let (tag, value) = match completion {
                Completion::Fulfill(value) => (0, value),
                Completion::Reject(value) => (1, value),
            };
            bytes.tag(tag);
            bytes.word(value.0);
        }
        JobKind::Thenable {
            promise,
            receiver,
            method,
        } => {
            bytes.word(promise.0);
            bytes.word(receiver.0);
            bytes.word(method.0);
        }
    }
    bytes
}

// req: PROMISE-CODEC-JOB-1, PROMISE-CODEC-DECODE-1
pub fn decode_job(bytes: &[u8]) -> Result<Job, DecodeError> {
    let mut reader = Reader(bytes);
    let is_reaction = match reader.tag()? {
        0 => true,
        1 => false,
        _ => return Err(DecodeError::InvalidTag),
    };
    let compartment = CompartmentId(reader.word()?);
    let active_script = reader.optional_word()?.map(ScriptId);
    let kind = if is_reaction {
        let action = read_action(&mut reader)?;
        let completion = match reader.tag()? {
            0 => Completion::Fulfill(ValueId(reader.word()?)),
            1 => Completion::Reject(ValueId(reader.word()?)),
            _ => return Err(DecodeError::InvalidTag),
        };
        JobKind::Reaction { action, completion }
    } else {
        JobKind::Thenable {
            promise: PromiseId(reader.word()?),
            receiver: ValueId(reader.word()?),
            method: CallableId(reader.word()?),
        }
    };
    reader.finish(Job {
        compartment,
        active_script,
        kind,
    })
}

// req: PROMISE-CODEC-QUEUE-1
pub fn encode_job_queue(queue: JobQueue) -> RecordBytes {
    let mut bytes = RecordBytes::new();
    bytes.word(queue.head);
    bytes.word(queue.count);
    bytes
}

// req: PROMISE-CODEC-QUEUE-1
pub fn decode_job_queue(bytes: &[u8]) -> Result<JobQueue, DecodeError> {
    let mut reader = Reader(bytes);
    let queue = JobQueue {
        head: reader.word()?,
        count: reader.word()?,
    };
    reader.finish(queue)
}
