#![forbid(unsafe_code)]

use std::hint::black_box;
use std::time::{Duration, Instant};

use pigiron_promise_codec::{
    decode_job, decode_job_queue, decode_promise_state, decode_reaction, decode_resolver_gate,
    encode_job, encode_job_queue, encode_promise_state, encode_reaction, encode_resolver_gate,
    job_key, job_queue_key, promise_state_key, reaction_key, resolver_gate_key, DecodeError,
    RecordBytes, ResolverGateId,
};
use pigiron_promise_jobs::{
    CallableId, CapabilityId, CompartmentId, Completion, ContinuationId, Job, JobKind, JobQueue,
    PromiseId, PromiseState, Reaction, ReactionAction, ReactionBranch, ResolverGate, ScriptId,
    ValueId,
};

type Verdict = Result<(), &'static str>;
type Decoder<T> = fn(&[u8]) -> Result<T, DecodeError>;

const A: u64 = 0x0102_0304_0506_0708;
const B: u64 = 0;
const C: u64 = u64::MAX;
const D: u64 = 9;
const E: u64 = 10;
const F: u64 = 11;
const G: u64 = 12;

fn verify(condition: bool) -> Verdict {
    condition.then_some(()).ok_or("specgraph assertion")
}

fn unhex(hex: &str) -> Result<Vec<u8>, &'static str> {
    if hex.len() % 2 != 0 || !hex.is_ascii() {
        return Err("malformed hex fixture");
    }
    (0..hex.len())
        .step_by(2)
        .map(|index| {
            u8::from_str_radix(&hex[index..index + 2], 16).map_err(|_| "malformed hex fixture")
        })
        .collect()
}

fn value_case<T: Copy + Eq>(
    value: T,
    bytes: &[u8],
    encode: fn(T) -> RecordBytes,
    decode: Decoder<T>,
) -> Verdict {
    verify(encode(value).as_slice() == bytes)?;
    let decoded = decode(bytes).map_err(|_| "specgraph assertion")?;
    verify(decoded == value)?;
    verify(encode(decoded).as_slice() == bytes)?;
    for end in 0..bytes.len() {
        verify(decode(&bytes[..end]) == Err(DecodeError::Truncated))?;
    }
    let mut extended = bytes.to_vec();
    extended.push(0);
    verify(decode(&extended) == Err(DecodeError::TrailingBytes))
}

fn state_case(value: PromiseState, hex: &str) -> Verdict {
    value_case(
        value,
        &unhex(hex)?,
        encode_promise_state,
        decode_promise_state,
    )
}

fn gate_case(value: ResolverGate, hex: &str) -> Verdict {
    value_case(
        value,
        &unhex(hex)?,
        encode_resolver_gate,
        decode_resolver_gate,
    )
}

fn reaction_case(value: Reaction, hex: &str) -> Verdict {
    value_case(value, &unhex(hex)?, encode_reaction, decode_reaction)
}

fn job_case(value: Job, hex: &str) -> Verdict {
    value_case(value, &unhex(hex)?, encode_job, decode_job)
}

fn queue_case(value: JobQueue, hex: &str) -> Verdict {
    value_case(value, &unhex(hex)?, encode_job_queue, decode_job_queue)
}

fn then(handler: Option<u64>, result: u64) -> ReactionAction {
    ReactionAction::Then {
        handler: handler.map(CallableId),
        result: CapabilityId(result),
    }
}

fn resume(id: u64) -> ReactionAction {
    ReactionAction::Resume(ContinuationId(id))
}

fn branch(compartment: u64, action: ReactionAction) -> ReactionBranch {
    ReactionBranch {
        compartment: CompartmentId(compartment),
        action,
    }
}

fn reaction(on_fulfilled: ReactionBranch, on_rejected: ReactionBranch) -> Reaction {
    Reaction {
        on_fulfilled,
        on_rejected,
    }
}

fn job(compartment: u64, script: Option<u64>, kind: JobKind) -> Job {
    Job {
        compartment: CompartmentId(compartment),
        active_script: script.map(ScriptId),
        kind,
    }
}

fn reaction_job(action: ReactionAction, completion: Completion) -> JobKind {
    JobKind::Reaction { action, completion }
}

fn thenable(promise: u64, receiver: u64, method: u64) -> JobKind {
    JobKind::Thenable {
        promise: PromiseId(promise),
        receiver: ValueId(receiver),
        method: CallableId(method),
    }
}

fn fulfill(value: u64) -> Completion {
    Completion::Fulfill(ValueId(value))
}

fn reject(value: u64) -> Completion {
    Completion::Reject(ValueId(value))
}

fn queue(head: u64, count: u64) -> JobQueue {
    JobQueue { head, count }
}

// Canonical fixtures extracted from the three spec vector tables.
// check: PROMISE-CODEC-KEY-1
#[test]
fn canonical_keys() -> Result<(), &'static str> {
    verify(
        promise_state_key(PromiseId(A)).as_slice() == unhex("70726f6d6973652f010102030405060708")?,
    )?;
    verify(
        resolver_gate_key(ResolverGateId(A)).as_slice()
            == unhex("70726f6d6973652f020102030405060708")?,
    )?;
    verify(
        reaction_key(PromiseId(A), B).as_slice()
            == unhex("70726f6d6973652f0301020304050607080000000000000000")?,
    )?;
    verify(
        reaction_key(PromiseId(C), A).as_slice()
            == unhex("70726f6d6973652f03ffffffffffffffff0102030405060708")?,
    )?;
    verify(job_key(C).as_slice() == unhex("70726f6d6973652f04ffffffffffffffff")?)?;
    verify(job_key(B).as_slice() == unhex("70726f6d6973652f040000000000000000")?)?;
    verify(job_queue_key().as_slice() == unhex("70726f6d6973652f05")?)?;
    Ok(())
}

// check: PROMISE-CODEC-STATE-1, PROMISE-CODEC-QUEUE-1, PROMISE-CODEC-DECODE-1
#[test]
fn canonical_state_values() -> Result<(), &'static str> {
    state_case(PromiseState::Pending { count: C }, "00ffffffffffffffff")?;
    state_case(PromiseState::Settled(fulfill(A)), "010102030405060708")?;
    state_case(PromiseState::Settled(reject(B)), "020000000000000000")?;
    Ok(())
}

// check: PROMISE-CODEC-STATE-1, PROMISE-CODEC-DECODE-1
#[test]
fn canonical_gate_values() -> Result<(), &'static str> {
    gate_case(ResolverGate::Open, "00")?;
    gate_case(ResolverGate::Used, "01")?;
    Ok(())
}

// check: PROMISE-CODEC-REACTION-1, PROMISE-CODEC-WORK-1, PROMISE-CODEC-DECODE-1
#[test]
fn canonical_reaction_values() -> Result<(), &'static str> {
    reaction_case(reaction(branch(A, then(Some(B), C)), branch(D, then(Some(E), F))), "010203040506070800010000000000000000ffffffffffffffff00000000000000090001000000000000000a000000000000000b")?;
    reaction_case(
        reaction(branch(A, resume(C)), branch(D, then(None, E))),
        "010203040506070801ffffffffffffffff00000000000000090000000000000000000a",
    )?;
    Ok(())
}

// check: PROMISE-CODEC-JOB-1, PROMISE-CODEC-DECODE-1
#[test]
fn canonical_job_values() -> Result<(), &'static str> {
    job_case(job(A, Some(B), reaction_job(then(Some(C), D), reject(E))), "0001020304050607080100000000000000000001ffffffffffffffff000000000000000901000000000000000a")?;
    job_case(
        job(D, None, reaction_job(resume(F), fulfill(G))),
        "0000000000000000090001000000000000000b00000000000000000c",
    )?;
    job_case(
        job(A, Some(E), thenable(C, B, D)),
        "01010203040506070801000000000000000affffffffffffffff00000000000000000000000000000009",
    )?;
    job_case(
        job(A, None, thenable(C, B, D)),
        "01010203040506070800ffffffffffffffff00000000000000000000000000000009",
    )?;
    Ok(())
}

// check: PROMISE-CODEC-QUEUE-1, PROMISE-CODEC-DECODE-1
#[test]
fn canonical_queue_values() -> Result<(), &'static str> {
    queue_case(queue(A, B), "01020304050607080000000000000000")?;
    queue_case(queue(C, C), "ffffffffffffffffffffffffffffffff")?;
    queue_case(queue(C, A), "ffffffffffffffff0102030405060708")?;
    Ok(())
}

// check: PROMISE-CODEC-DECODE-1, PROMISE-CODEC-WORK-1
#[test]
fn canonical_decode_errors() -> Result<(), &'static str> {
    verify(decode_promise_state(&unhex("03")?) == Err(DecodeError::InvalidTag))?;
    verify(decode_resolver_gate(&unhex("0200")?) == Err(DecodeError::InvalidTag))?;
    verify(decode_reaction(&unhex("010203040506070802")?) == Err(DecodeError::InvalidTag))?;
    verify(decode_reaction(&unhex("010203040506070800ff")?) == Err(DecodeError::InvalidTag))?;
    verify(
        decode_reaction(&unhex(
            "010203040506070801ffffffffffffffff00000000000000090002",
        )?) == Err(DecodeError::InvalidTag),
    )?;
    verify(decode_job(&unhex("02")?) == Err(DecodeError::InvalidTag))?;
    verify(decode_job(&unhex("01010203040506070880")?) == Err(DecodeError::InvalidTag))?;
    verify(decode_job(&unhex("0001020304050607080002")?) == Err(DecodeError::InvalidTag))?;
    verify(
        decode_job(&unhex("0001020304050607080001000000000000000b02")?)
            == Err(DecodeError::InvalidTag),
    )?;
    let mut long = unhex("01010203040506070800ffffffffffffffff00000000000000000000000000000009")?;
    long.resize(long.len() + 65_536, 0);
    verify(decode_job(&long) == Err(DecodeError::TrailingBytes))?;
    Ok(())
}

// check: PROMISE-CODEC-DECODE-1, PROMISE-CODEC-STATE-1
#[test]
fn invalid_gate_tag_precedes_trailing_bytes() -> Result<(), &'static str> {
    for tag in [2, u8::MAX] {
        for suffix in [0, 1, 2, u8::MAX] {
            let bytes = [tag, suffix, 0, u8::MAX];
            for len in 1..=bytes.len() {
                verify(decode_resolver_gate(&bytes[..len]) == Err(DecodeError::InvalidTag))?;
            }
        }
    }
    Ok(())
}

// check: PROMISE-CODEC-DECODE-1, PROMISE-CODEC-QUEUE-1
#[test]
fn queue_suffix_is_trailing_data() -> Result<(), &'static str> {
    for (head, count) in [(0, 0), (0, u64::MAX), (u64::MAX, 0), (u64::MAX, u64::MAX)] {
        let mut bytes = [0; 20];
        bytes[..8].copy_from_slice(&head.to_be_bytes());
        bytes[8..16].copy_from_slice(&count.to_be_bytes());
        verify(decode_job_queue(&bytes[..15]) == Err(DecodeError::Truncated))?;
        verify(decode_job_queue(&bytes[..16]) == Ok(queue(head, count)))?;
        for suffix in [0, 1, 2, u8::MAX] {
            bytes[16..].fill(suffix);
            for len in 17..=bytes.len() {
                verify(decode_job_queue(&bytes[..len]) == Err(DecodeError::TrailingBytes))?;
            }
        }
    }
    Ok(())
}

// check: PROMISE-CODEC-JOB-1, PROMISE-CODEC-QUEUE-1, PROMISE-CODEC-DECODE-1
#[test]
fn reaction_job_compartment_and_completion_boundaries() -> Result<(), &'static str> {
    for (compartment, compartment_hex) in [(0, "0000000000000000"), (C, "ffffffffffffffff")] {
        for (value, value_hex) in [(0, "0000000000000000"), (C, "ffffffffffffffff")] {
            for (tag, completion) in [("00", fulfill(value)), ("01", reject(value))] {
                let record = job(compartment, None, reaction_job(resume(1), completion));
                let hex = format!("00{compartment_hex}00010000000000000001{tag}{value_hex}");
                job_case(record, &hex)?;
            }
        }
    }
    Ok(())
}

fn gate_rejection_time(bytes: &[u8]) -> Result<Duration, &'static str> {
    let start = Instant::now();
    for _ in 0..64 {
        verify(
            black_box(decode_resolver_gate(black_box(bytes))) == Err(DecodeError::TrailingBytes),
        )?;
    }
    Ok(start.elapsed())
}

// check: PROMISE-CODEC-DECODE-1, PROMISE-CODEC-WORK-1
#[test]
fn gate_rejection_work_is_independent_of_suffix_length() -> Result<(), &'static str> {
    let short = [0; 64];
    let long = vec![0; 1024 * 1024];
    gate_rejection_time(&short)?;
    gate_rejection_time(&long)?;
    // Compare equal call counts on inputs whose lengths differ by 16,384×. Alternate
    // order and use the median ratio so isolated scheduling delays do not decide the result.
    let mut ratios = [0.0; 7];
    for (index, ratio) in ratios.iter_mut().enumerate() {
        let (small, large) = if index % 2 == 0 {
            (gate_rejection_time(&short)?, gate_rejection_time(&long)?)
        } else {
            let large = gate_rejection_time(&long)?;
            (gate_rejection_time(&short)?, large)
        };
        // Give batches near clock resolution a conservative comparison baseline.
        *ratio = large.as_secs_f64() / small.max(Duration::from_micros(2)).as_secs_f64();
    }
    ratios.sort_by(f64::total_cmp);
    verify(ratios[ratios.len() / 2] <= 32.0)
}

fn next_word(seed: &mut u64) -> u64 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    *seed
}

#[derive(Default)]
struct Layout {
    bytes: Vec<u8>,
    // An offset and the highest allowed tag at that offset.
    tags: Vec<(usize, u8)>,
}

impl Layout {
    fn word(&mut self, value: u64) {
        self.bytes.extend(value.to_be_bytes());
    }

    fn tag(&mut self, value: u8, max: u8) {
        self.tags.push((self.bytes.len(), max));
        self.bytes.push(value);
    }

    fn option(&mut self, value: Option<u64>) {
        self.tag(u8::from(value.is_some()), 1);
        if let Some(word) = value {
            self.word(word);
        }
    }

    fn action(&mut self, flavor: usize, first: u64, second: u64) -> ReactionAction {
        if flavor == 2 {
            self.tag(1, 1);
            self.word(first);
            return resume(first);
        }
        self.tag(0, 1);
        let handler = (flavor == 1).then_some(first);
        self.option(handler);
        self.word(second);
        then(handler, second)
    }

    fn check<T: Copy + Eq>(
        &self,
        value: T,
        encode: fn(T) -> RecordBytes,
        decode: Decoder<T>,
    ) -> Verdict {
        verify(self.bytes.len() <= 52)?;
        value_case(value, &self.bytes, encode, decode)?;
        for &(offset, max) in &self.tags {
            let mut invalid = self.bytes.clone();
            for bad_tag in (max + 1)..=u8::MAX {
                invalid[offset] = bad_tag;
                // The same invalid tag outranks either missing required fields or extra data.
                verify(decode(&invalid[..=offset]) == Err(DecodeError::InvalidTag))?;
                invalid.push(0x80);
                verify(decode(&invalid) == Err(DecodeError::InvalidTag))?;
                invalid.pop();
            }
        }
        Ok(())
    }
}

// check: PROMISE-CODEC-REACTION-1, PROMISE-CODEC-DECODE-1, PROMISE-CODEC-WORK-1
#[test]
fn reaction_layouts_and_tag_positions() -> Result<(), &'static str> {
    let mut seed = 0xf2d7_5d37_0921_fac1;
    for fulfilled in 0..3 {
        for rejected in 0..3 {
            for trial in 0..16 {
                let [a, b, c, d, e, f] = if trial == 0 {
                    [0, u64::MAX, u64::MAX, u64::MAX, 0, 0]
                } else {
                    core::array::from_fn(|_| next_word(&mut seed))
                };
                let mut layout = Layout::default();
                layout.word(a);
                let first = branch(a, layout.action(fulfilled, b, c));
                layout.word(d);
                let second = branch(d, layout.action(rejected, e, f));
                layout.check(reaction(first, second), encode_reaction, decode_reaction)?;
            }
        }
    }
    Ok(())
}

// check: PROMISE-CODEC-JOB-1, PROMISE-CODEC-DECODE-1, PROMISE-CODEC-WORK-1
#[test]
fn job_layouts_and_tag_positions() -> Result<(), &'static str> {
    let mut seed = 0x96ec_5c39_9b74_a714;
    for with_script in [false, true] {
        for action in 0..3 {
            for rejecting in [false, true] {
                for trial in 0..16 {
                    let [compartment, script, first, second, value] = if trial == 0 {
                        [u64::MAX, u64::MAX, 0, u64::MAX, 0]
                    } else {
                        core::array::from_fn(|_| next_word(&mut seed))
                    };
                    let script = with_script.then_some(script);
                    let mut layout = Layout::default();
                    layout.tag(0, 1);
                    layout.word(compartment);
                    layout.option(script);
                    let action = layout.action(action, first, second);
                    layout.tag(u8::from(rejecting), 1);
                    layout.word(value);
                    let completion = if rejecting {
                        reject(value)
                    } else {
                        fulfill(value)
                    };
                    let record = job(compartment, script, reaction_job(action, completion));
                    layout.check(record, encode_job, decode_job)?;
                }
            }
        }

        for trial in 0..16 {
            let [compartment, script, promise, receiver, method] = if trial == 0 {
                [0, u64::MAX, 0, u64::MAX, 0]
            } else {
                core::array::from_fn(|_| next_word(&mut seed))
            };
            let script = with_script.then_some(script);
            let mut layout = Layout::default();
            layout.tag(1, 1);
            layout.word(compartment);
            layout.option(script);
            for word in [promise, receiver, method] {
                layout.word(word);
            }
            let record = job(compartment, script, thenable(promise, receiver, method));
            layout.check(record, encode_job, decode_job)?;
        }
    }
    Ok(())
}

// check: PROMISE-CODEC-STATE-1, PROMISE-CODEC-QUEUE-1, PROMISE-CODEC-DECODE-1
#[test]
fn arbitrary_state_gate_and_queue_words() -> Result<(), &'static str> {
    let mut seed = 0x33b1_822f_68a1_d420;
    for (tag, value) in [(0, ResolverGate::Open), (1, ResolverGate::Used)] {
        let mut layout = Layout::default();
        layout.tag(tag, 1);
        layout.check(value, encode_resolver_gate, decode_resolver_gate)?;
    }
    for trial in 0..64 {
        let (first, second) = match trial {
            0 => (0, 0),
            1 => (0, u64::MAX),
            2 => (u64::MAX, 0),
            _ => (next_word(&mut seed), next_word(&mut seed)),
        };
        for (tag, state) in [
            (0, PromiseState::Pending { count: first }),
            (1, PromiseState::Settled(fulfill(first))),
            (2, PromiseState::Settled(reject(first))),
        ] {
            let mut layout = Layout::default();
            layout.tag(tag, 2);
            layout.word(first);
            layout.check(state, encode_promise_state, decode_promise_state)?;
        }
        let mut layout = Layout::default();
        layout.word(first);
        layout.word(second);
        layout.check(queue(first, second), encode_job_queue, decode_job_queue)?;
    }
    Ok(())
}

fn key(selector: u8, words: &[u64]) -> Vec<u8> {
    let mut result = b"promise/".to_vec();
    result.push(selector);
    result.extend(words.iter().flat_map(|word| word.to_be_bytes()));
    result
}

// check: PROMISE-CODEC-KEY-1, PROMISE-CODEC-WORK-1
#[test]
fn arbitrary_key_words() -> Result<(), &'static str> {
    let mut seed = 0x56ba_e1b3_8535_b625;
    for trial in 0..64 {
        let (first, second) = match trial {
            0 => (0, u64::MAX),
            1 => (u64::MAX, 0),
            _ => (next_word(&mut seed), next_word(&mut seed)),
        };
        verify(promise_state_key(PromiseId(first)).as_slice() == key(1, &[first]))?;
        verify(resolver_gate_key(ResolverGateId(first)).as_slice() == key(2, &[first]))?;
        verify(reaction_key(PromiseId(first), second).as_slice() == key(3, &[first, second]))?;
        verify(job_key(first).as_slice() == key(4, &[first]))?;
        verify(job_queue_key().as_slice() == key(5, &[]))?;
    }
    Ok(())
}
