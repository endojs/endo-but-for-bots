//! Scanning a short word costs the lexer one allocation, the word's
//! `SymbolName`.
//! The word itself and its UTF-16 units go through buffers the lexer keeps
//! between tokens, so a program of many short identifiers and keywords (the
//! `parse` fixture of `xs_performance_bench`) does not pay for a fresh
//! string, a clone of it and a temporary unit vector at every word.
//!
//! This binary's global allocator counts the allocations the calling thread
//! makes while the count is armed, as in `ironhorse-vm`'s
//! `teardown_allocation.rs`. The counting allocator is this binary's only
//! `unsafe`: [`GlobalAlloc`] cannot be implemented without it. It forwards
//! every call to [`System`] unchanged. The library root stays
//! `forbid(unsafe_code)`.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use ironhorse_compile::{Lexer, Token};

/// Forwards to [`System`], counting the calling thread's allocations while
/// that thread is in [`allocations_in`].
struct CountingAllocator;

thread_local! {
    /// `Some(count)` while this thread's allocations are being counted. A
    /// const-initialized `Cell` needs no lazy initialization and no
    /// destructor, so reading it never allocates.
    static COUNTED: Cell<Option<usize>> = const { Cell::new(None) };
}

fn note_allocation() {
    // `try_with`: a thread being torn down may allocate after its locals.
    let _ = COUNTED.try_with(|counted| {
        if let Some(count) = counted.get() {
            counted.set(Some(count + 1));
        }
    });
}

// SAFETY: every method forwards its arguments to `System` unchanged, so each
// upholds the `GlobalAlloc` contract exactly as `System` does. Counting only
// touches a thread-local `Cell`, which never allocates or unwinds.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note_allocation();
        System.alloc(layout)
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        note_allocation();
        System.alloc_zeroed(layout)
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        note_allocation();
        System.realloc(ptr, layout, new_size)
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout)
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

/// How many allocations (and reallocations) `f` makes on this thread.
fn allocations_in(f: impl FnOnce()) -> usize {
    COUNTED.set(Some(0));
    f();
    COUNTED.replace(None).expect("the count was armed")
}

#[test]
fn a_scanned_word_allocates_only_its_symbol() {
    // Words of at most eight bytes: `SymbolName::from_units` grows its own
    // bytes from a capacity of eight, so a longer name reallocates there.
    let source = "if false var branch name ".repeat(400);
    let mut lexer = Lexer::new(&source);
    let mut words = 0;
    let allocations = allocations_in(|| loop {
        let lexeme = lexer.next().expect("the source scans");
        if lexeme.token == Token::Eof {
            break;
        }
        assert!(lexeme.symbol.is_some(), "every token here is a word");
        words += 1;
    });
    assert_eq!(words, 2000);
    // The reusable buffers grow a few times, once, to the longest word.
    let allowance = 16;
    assert!(
        allocations <= words + allowance,
        "{words} words made {allocations} allocations"
    );
}
