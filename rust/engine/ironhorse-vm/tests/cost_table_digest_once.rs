//! The cost table digest is computed once per process: snapshot opens and
//! checkpoints read it through `ironhorse_vm::cost_table::digest`, which must
//! return the meter crate's digest without hashing the table again.

use std::hint::black_box;
use std::time::{Duration, Instant};

fn minimum_of(iterations: usize, mut call: impl FnMut() -> [u8; 32]) -> Duration {
    let mut best = Duration::MAX;
    for _ in 0..iterations {
        let start = Instant::now();
        black_box(call());
        best = best.min(start.elapsed());
    }
    best
}

#[test]
fn memoized_digest_matches_the_meter_digest() {
    let expected = ironhorse_meter::digest();
    assert_eq!(ironhorse_vm::cost_table::digest(), expected);
    assert_eq!(ironhorse_vm::cost_table::digest(), expected);
}

#[test]
fn memoized_digest_is_not_recomputed() {
    ironhorse_vm::cost_table::digest();
    let direct = minimum_of(1_000, ironhorse_meter::digest);
    let memoized = minimum_of(1_000, ironhorse_vm::cost_table::digest);
    assert!(
        memoized * 10 <= direct,
        "memoized digest took {memoized:?}, direct {direct:?}: expected at least ten times faster"
    );
}
