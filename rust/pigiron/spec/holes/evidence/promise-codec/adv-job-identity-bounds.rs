#![forbid(unsafe_code)]

use pigiron_promise_codec::{decode_job, encode_job};
use pigiron_promise_jobs::{
    CompartmentId, Completion, ContinuationId, Job, JobKind, ReactionAction, ValueId,
};

// check: PROMISE-CODEC-JOB-1, PROMISE-CODEC-QUEUE-1
#[test]
fn reaction_job_retains_zero_compartment_and_max_completion() -> Result<(), &'static str> {
    let job = Job {
        compartment: CompartmentId(0),
        active_script: None,
        kind: JobKind::Reaction {
            action: ReactionAction::Resume(ContinuationId(1)),
            completion: Completion::Reject(ValueId(u64::MAX)),
        },
    };
    let canonical: [u8; 28] = [
        0, // Reaction job
        0, 0, 0, 0, 0, 0, 0, 0, // Compartment
        0, // No active script
        1, // Resume
        0, 0, 0, 0, 0, 0, 0, 1, // Continuation
        1, // Reject
        255, 255, 255, 255, 255, 255, 255, 255, // Completion value
    ];
    if encode_job(job).as_slice() != canonical || decode_job(&canonical) != Ok(job) {
        return Err("specgraph assertion");
    }
    Ok(())
}
