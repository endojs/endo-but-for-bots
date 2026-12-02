#![forbid(unsafe_code)]

use std::hint::black_box;
use std::time::{Duration, Instant};

use pigiron_promise_codec::{
    decode_job, decode_job_queue, decode_resolver_gate, encode_job, DecodeError, RecordBytes,
};
use pigiron_promise_jobs::{
    CompartmentId, Completion, ContinuationId, Job, JobKind, JobQueue, ReactionAction, ScriptId,
    ValueId,
};

type Verdict = Result<(), &'static str>;
type Decoder<T> = fn(&[u8]) -> Result<T, DecodeError>;

const C: u64 = u64::MAX;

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

fn job_case(value: Job, hex: &str) -> Verdict {
    value_case(value, &unhex(hex)?, encode_job, decode_job)
}

fn resume(id: u64) -> ReactionAction {
    ReactionAction::Resume(ContinuationId(id))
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

fn fulfill(value: u64) -> Completion {
    Completion::Fulfill(ValueId(value))
}

fn reject(value: u64) -> Completion {
    Completion::Reject(ValueId(value))
}

fn queue(head: u64, count: u64) -> JobQueue {
    JobQueue { head, count }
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
