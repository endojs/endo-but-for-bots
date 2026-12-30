//! Ordering a quantifier's two bounds (`{n,m}`, test262
//! `built-ins/RegExp/quantifier-integer-limit.js`) needs their exact values,
//! which may exceed any integer. The compiler compares the digits where they
//! lie in its pattern buffer, which the payload allowance already charged.
//! A copy of each bound's digits into its own vector would be storage the
//! allowance never sees: two vectors as long as the pattern, outside
//! `MAX_COMPILE_PAYLOAD_BYTES`.
//!
//! This binary's global allocator counts, on the measuring thread only, the
//! allocations made and the peak requested bytes, as
//! `ironhorse-compile/tests/block_memory.rs` does. The counting allocator is
//! this binary's only `unsafe`: [`GlobalAlloc`] cannot be implemented
//! without it. It forwards every call to [`System`] unchanged. The library
//! root stays `forbid(unsafe_code)`.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use ironhorse_regexp::{compile, CompileError};

struct CountingAllocator;

#[derive(Clone, Copy, Default)]
struct Tally {
    allocations: usize,
    live: isize,
    peak: isize,
}

thread_local! {
    /// `Some(tally)` while this thread's allocations are being counted. A
    /// const-initialized `Cell` needs no lazy initialization and no
    /// destructor, so reading it never allocates.
    static TALLY: Cell<Option<Tally>> = const { Cell::new(None) };
}

fn note(grow: isize, counts: bool) {
    let _ = TALLY.try_with(|cell| {
        if let Some(mut tally) = cell.get() {
            tally.allocations += usize::from(counts);
            tally.live += grow;
            tally.peak = tally.peak.max(tally.live);
            cell.set(Some(tally));
        }
    });
}

// SAFETY: every method forwards its arguments to `System` unchanged, so each
// upholds the `GlobalAlloc` contract exactly as `System` does. Counting only
// touches a thread-local `Cell`, which never allocates or unwinds.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note(layout.size() as isize, true);
        System.alloc(layout)
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        note(layout.size() as isize, true);
        System.alloc_zeroed(layout)
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        note(new_size as isize - layout.size() as isize, true);
        System.realloc(ptr, layout, new_size)
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        note(-(layout.size() as isize), false);
        System.dealloc(ptr, layout)
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

/// Compile `pattern` with this thread's allocations counted. The pattern
/// string is built before counting starts.
fn tallied(pattern: &str) -> (Result<(), CompileError>, Tally) {
    TALLY.set(Some(Tally::default()));
    let result = compile(pattern, "").map(drop);
    (result, TALLY.replace(None).expect("the tally was armed"))
}

/// `b{1000…0,1000…1}`: two bounds of `digits` digits each, in order, after
/// as many leading zeros, so the comparison must read every digit.
fn braced(digits: usize) -> String {
    let zeros = "0".repeat(digits);
    let tail = "0".repeat(digits - 1);
    format!("b{{{zeros}1{tail},{zeros}1{}1}}", &tail[1..])
}

#[test]
fn ordering_long_bounds_allocates_nothing_per_digit() {
    let (short_result, short) = tallied(&braced(16));
    let (long_result, long) = tallied(&braced(1 << 20));
    assert!(short_result.is_ok(), "{short_result:?}");
    assert!(long_result.is_ok(), "{long_result:?}");
    // The pattern buffer is one allocation however long the pattern; a
    // growing digit vector would add a reallocation per doubling.
    assert_eq!(
        long.allocations, short.allocations,
        "allocations: {} for 16-digit bounds, {} for 2^20",
        short.allocations, long.allocations
    );
    // The pattern buffer itself: a NUL-terminated UTF-8 copy of the 2^22 + 4
    // bytes, prepaid at three bytes per byte. Digit copies would add about
    // 2^22 more.
    let pattern_bytes = braced(1 << 20).len() as isize;
    let growth = long.peak - short.peak;
    assert!(
        growth <= pattern_bytes + 4096,
        "peak grew {growth} bytes for a {pattern_bytes}-byte pattern"
    );
}

#[test]
fn long_bounds_out_of_order_are_a_syntax_error() {
    let digits = 1 << 20;
    let tail = "0".repeat(digits);
    let pattern = format!("b{{1{tail}1,1{tail}0}}");
    let (result, _) = tallied(&pattern);
    assert!(matches!(result, Err(CompileError::Syntax(_))), "{result:?}");
}
