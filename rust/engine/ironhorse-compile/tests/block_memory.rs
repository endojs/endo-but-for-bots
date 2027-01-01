//! The compiler's memory per empty block, the shape of test262's
//! `staging/sm/regress/regress-610026.js`, which evals `"{}"` repeated 2^21
//! and then about 2^22 times. XS compiles the whole case in under a gigabyte;
//! the parse tree here once held four heap blocks per `{}` (a `Block` and its
//! `Statements`, each a node and a one-slot child vector) and the parser's
//! stack kept a second copy of the top-level statement list, so a 2^22-block
//! eval needed well over 2 GB. A one-child node now holds its child inline,
//! a node is a 72-byte allocation, and a list that takes the whole stack
//! takes its buffer.
//!
//! This binary's global allocator counts, on the measuring thread only, the
//! allocations made and the live and peak requested bytes. The bounds hold
//! on the change and fail on the code before it (4 allocations, 312 bytes
//! retained and a 584-byte compile peak per block).
//!
//! The counting allocator is this binary's only `unsafe`: [`GlobalAlloc`]
//! cannot be implemented without it. It forwards every call to [`System`]
//! unchanged. The library roots stay `forbid(unsafe_code)`.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use ironhorse_compile::{compile_with, Parser};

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

/// Run `f` with this thread's allocations counted, returning its result and
/// the tally (live bytes are what `f` left allocated, its result included).
fn tallied<T>(f: impl FnOnce() -> T) -> (T, Tally) {
    TALLY.set(Some(Tally::default()));
    let result = f();
    (result, TALLY.replace(None).expect("the tally was armed"))
}

const BLOCKS: usize = 1 << 12;

fn per_block(n: impl TryInto<u64>) -> f64 {
    n.try_into().ok().expect("a non-negative count") as f64 / BLOCKS as f64
}

#[test]
fn an_empty_block_parses_into_two_allocations_and_about_200_bytes() {
    let source = "{}".repeat(BLOCKS);
    let mut parser = Parser::new(&source, false, false).expect("lexer");
    let (tree, tally) = tallied(|| parser.parse_program(false).expect("parses"));
    let allocations = per_block(tally.allocations);
    let retained = per_block(tally.live);
    // The tree and the parser's stack together: a `Block` node and its
    // `Statements` node (72 bytes each), the block's slot in the program's
    // statement list (32), and the stack's room for it (32).
    assert!(
        allocations <= 2.1,
        "{allocations:.2} allocations per empty block"
    );
    assert!(
        retained <= 216.0,
        "{retained:.1} bytes retained per empty block"
    );
    drop(tree);
}

#[test]
fn compiling_empty_blocks_peaks_under_500_bytes_each() {
    let source = "{}".repeat(BLOCKS);
    let (bytecode, tally) = tallied(|| compile_with(&source, false).expect("compiles"));
    let peak = per_block(tally.peak);
    // The parse tree above, live through scoping, beside the scope tree: a
    // 104-byte scope per block in a doubling vector, and its node-scope entries.
    assert!(peak <= 500.0, "{peak:.1} bytes per empty block at the peak");
    assert!(!bytecode.is_empty());
}
