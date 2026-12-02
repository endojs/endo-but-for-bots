#![forbid(unsafe_code)]

use pigiron_promise_jobs::*;

// check: PROMISE-ENQUEUE-1
#[test]
fn thenable_enqueue_preserves_full_width_identities() -> Result<(), &'static str> {
    let mut queue = JobQueue { head: 8, count: 2 };
    let job = Job {
        compartment: CompartmentId(3),
        active_script: None,
        kind: JobKind::Thenable {
            promise: PromiseId(0x100_0000_000C),
            receiver: ValueId(0x200_0000_000D),
            method: CallableId(0x400_0000_000E),
        },
    };
    if queue.enqueue(job) == Ok(JobWrite { index: 10, job }) {
        Ok(())
    } else {
        Err("specgraph assertion")
    }
}
