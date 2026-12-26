//! A run on a thread whose cancel flag is set stops at XS's next meter check.
//!
//! The test262 runner bounds each case by wall clock and abandons a worker
//! that does not answer. Before this hook an XS run that never finishes
//! (`[...it]` over an iterator whose `next()` returns a primitive, from
//! test262's `staging/sm/generators/iterator-next-non-object.js`) kept
//! looping and allocating in the abandoned thread until the batch process
//! exited.

use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

fn run_on_cancellable_thread(
    source: &'static str,
    flag: Arc<AtomicI32>,
) -> mpsc::Receiver<xs_oracle::OracleOutcome> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        xs_oracle::cancel_thread_runs_on(flag);
        let _ = tx.send(xs_oracle::run(source).expect("oracle starts"));
    });
    rx
}

#[test]
fn setting_the_flag_stops_a_run_that_never_finishes() {
    for source in [
        "for (;;) {}",
        "var it = {[Symbol.iterator]() { return { next() { return 1; } }; }}; [...it]",
    ] {
        let flag = Arc::new(AtomicI32::new(0));
        let rx = run_on_cancellable_thread(source, flag.clone());
        assert!(
            rx.recv_timeout(Duration::from_millis(300)).is_err(),
            "{source}: finished before the flag was set"
        );
        flag.store(1, Ordering::Relaxed);
        let outcome = rx
            .recv_timeout(Duration::from_secs(20))
            .unwrap_or_else(|_| panic!("{source}: still running 20 s after the flag was set"));
        assert!(!outcome.completed, "{source}");
        // XS_TOO_MUCH_COMPUTATION_EXIT (xsCommon.h), not a resource abort.
        assert_eq!(outcome.exit_status, 7, "{source}: {outcome:?}");
        assert!(!xs_oracle::is_resource_abort(outcome.exit_status));
    }
}

#[test]
fn an_unset_flag_leaves_the_result_and_computrons_alone() {
    let source = "var n = 0; for (var i = 0; i < 300000; i++) n += i; n";
    let plain = xs_oracle::run(source).expect("oracle starts");
    let rx = run_on_cancellable_thread(source, Arc::new(AtomicI32::new(0)));
    let flagged = rx
        .recv_timeout(Duration::from_secs(60))
        .expect("run finishes");
    assert!(plain.completed && flagged.completed);
    assert_eq!(flagged.result, plain.result);
    assert_eq!(flagged.computrons, plain.computrons);
    assert_eq!(flagged.meter_raw, plain.meter_raw);
}
