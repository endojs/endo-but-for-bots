//! Creating a property asks the key's id whether it names an array index or
//! `length`, without rendering the key's text: an object literal's keys, a
//! `defineProperty` and an `arr.length = n` write allocate nothing for the
//! question.
//!
//! The per-key cost is the slope between a 22-key and a 2-key literal, so
//! the loop, the object and the compile do not count; what remains is the
//! property slot's own growth, at most one allocation a key. Rendering the
//! text cost two more.
//!
//! The counting allocator is this binary's only `unsafe`, as in
//! `teardown_allocation.rs`: it forwards every call to [`System`] unchanged.
mod common;
use common::TestCompiler;

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use ironhorse_vm::{parse_symbols, Interp};

/// Forwards to [`System`], counting the calling thread's allocations while
/// that thread is in [`allocations_in`].
struct CountingAllocator;

thread_local! {
    /// `Some(count)` while this thread's allocations are being counted.
    static COUNTED: Cell<Option<usize>> = const { Cell::new(None) };
}

fn note_allocation() {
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

const ITERATIONS: usize = 1000;

/// A fresh machine with `source` compiled and linked; returns the machine
/// and the code to run.
fn prepared(source: &str) -> (Interp, Vec<u8>) {
    let mut machine = Interp::new();
    machine.set_source_compiler(std::rc::Rc::new(TestCompiler));
    let (code, symbols) =
        ironhorse_compile::compile_atoms_goal(source, ironhorse_compile::Goal::Script, false)
            .expect("compiles");
    machine.link_intrinsics(&parse_symbols(&symbols));
    (machine, code)
}

/// Run `source` on a fresh machine and return its completion value.
fn eval(source: &str) -> String {
    let (mut machine, code) = prepared(source);
    let outcome = machine.run(&code);
    assert!(outcome.completed, "{source:.80}: {:?}", outcome.halt);
    outcome.result
}

/// How many allocations running `source` makes, compile and link excluded.
fn run_allocations(source: &str) -> usize {
    let (mut machine, code) = prepared(source);
    COUNTED.set(Some(0));
    let outcome = machine.run(&code);
    let allocations = COUNTED.replace(None).expect("the count was armed");
    assert!(outcome.completed, "{source:.80}: {:?}", outcome.halt);
    allocations
}

fn on_big_stack<F: FnOnce() + Send + 'static>(f: F) {
    std::thread::Builder::new()
        .stack_size(ironhorse_vm::NATIVE_STACK_BYTES)
        .spawn(f)
        .unwrap()
        .join()
        .unwrap();
}

fn literal_loop(keys: usize) -> String {
    let properties: Vec<String> = (0..keys)
        .map(|k| format!("{}: {k}", char::from(b'a' + k as u8)))
        .collect();
    format!(
        "var o; for (var i = 0; i < {ITERATIONS}; i++) {{ o = {{ {} }}; }} 0",
        properties.join(", ")
    )
}

#[test]
fn a_literal_key_allocates_only_its_slot() {
    on_big_stack(|| {
        let few = run_allocations(&literal_loop(2));
        let many = run_allocations(&literal_loop(22));
        let per_key = many.saturating_sub(few) as f64 / (20 * ITERATIONS) as f64;
        // One for the slot, and a little collector noise; rendering the
        // key's text made it three.
        assert!(
            per_key < 1.5,
            "each literal key allocated {per_key:.2} times (2 keys: {few}, 22 keys: {many})"
        );
    });
}

#[test]
fn an_array_length_write_allocates_nothing_for_its_key() {
    on_big_stack(|| {
        let empty = run_allocations(&format!(
            "var a = [1, 2, 3]; for (var i = 0; i < {ITERATIONS}; i++) {{}} 0"
        ));
        let writes = run_allocations(&format!(
            "var a = [1, 2, 3]; for (var i = 0; i < {ITERATIONS}; i++) {{ a.length = 0; }} 0"
        ));
        let per_write = writes.saturating_sub(empty) as f64 / ITERATIONS as f64;
        assert!(
            per_write < 1.0,
            "each `a.length = 0` allocated {per_write:.2} times (empty loop: {empty}, writes: {writes})"
        );
    });
}

#[test]
fn the_answer_is_unchanged() {
    on_big_stack(|| {
        // The largest index is 2**32 - 2; one more is an ordinary name.
        assert_eq!(
            eval(
                "var o = {}; Object.defineProperty(o, '4294967295', { value: 1, \
                 enumerable: true }); Object.defineProperty(o, '4294967294', \
                 { value: 2, enumerable: true }); o[4] = 3; \
                 Object.keys(o).join()"
            ),
            "4,4294967294,4294967295"
        );
        // A lone surrogate is a name, not an index.
        assert_eq!(
            eval(
                "var o = { '\\uD800': 1, 1: 2 }; Object.defineProperty(o, '\\uD801', \
                 { value: 3, enumerable: true }); \
                 Object.keys(o).map(function (k) { return k.length + ':' + o[k]; }).join()"
            ),
            "1:2,1:1,1:3"
        );
        // `length` reached through a computed key, defined, written and
        // deleted on an array.
        assert_eq!(
            eval(
                "var k = 'len' + 'gth'; var a = [1, 2, 3, 4]; a[k] = 2; \
                 Object.defineProperty(a, k, { value: 1 }); \
                 var deleted = delete a[k]; \
                 a.length + ':' + a.join() + ':' + deleted"
            ),
            "1:1:false"
        );
        assert_eq!(
            eval(
                "var a = [1, 2, 3]; Object.defineProperty(a, '1', { get: function () \
                 { return 9; }, configurable: true }); a.length = 1; \
                 a.length + ':' + Object.keys(a).join() + ':' + (delete a[0])"
            ),
            "1:0:true"
        );
    });
}
