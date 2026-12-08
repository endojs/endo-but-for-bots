//! Interning a novel string property key does a bounded amount of host work.
//!
//! `o['k' + i] = i` interns a fresh name on every iteration. Each runtime
//! intern used to run a partial intrinsic install pass that cloned and
//! rescanned every intrinsic roster (more than 800 entries) to learn that the
//! guest's name matched none of them: about 20 microseconds per key, twenty
//! times the cost of setting a property under a cached key or a symbol, for
//! the same computrons. A pass over names no installer can react to is now
//! skipped.
//!
//! Wall time is too noisy to pin, so the test counts what the pass did:
//! allocations. Before the fix a novel key cost 394 allocations, nearly all of
//! them the pass; after it, 18 (its name, the string `'k' + i`, the property,
//! amortized table growth). The bound sits between the two. The computrons each program is charged
//! are pinned beside it, since the fix must not move the meter.
//!
//! The counting allocator is this binary's only `unsafe`: [`GlobalAlloc`]
//! cannot be implemented without it. It forwards every call to [`System`]
//! unchanged, as `teardown_allocation.rs` does.
mod common;
use common::TestCompiler;

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use ironhorse_vm::{parse_symbols, Interp};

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

/// Run `source` and return the allocations its run made on this thread and
/// the computrons it was charged. Compiling and linking are not counted.
fn run_counted(source: &str) -> (usize, u64) {
    let source = source.to_string();
    std::thread::Builder::new()
        .stack_size(ironhorse_vm::NATIVE_STACK_BYTES)
        .spawn(move || {
            let (code, symbols) = ironhorse_compile::compile_atoms(&source).unwrap();
            let mut machine = Interp::new();
            machine.set_source_compiler(std::rc::Rc::new(TestCompiler));
            machine.link_intrinsics(&parse_symbols(&symbols));
            COUNTED.set(Some(0));
            let outcome = machine.run(&code);
            let allocations = COUNTED.replace(None).expect("the count was armed");
            assert!(outcome.completed, "{:?}\n  {source}", outcome.halt);
            (allocations, outcome.computrons)
        })
        .unwrap()
        .join()
        .unwrap()
}

fn novel_keys(count: usize) -> String {
    format!("var o = {{}}; for (var i = 0; i < {count}; i++) o['k' + i] = i; 1")
}

#[test]
fn a_novel_string_key_does_not_rerun_the_intrinsic_install_pass() {
    let (fewer, fewer_computrons) = run_counted(&novel_keys(1_000));
    let (more, more_computrons) = run_counted(&novel_keys(2_000));
    // The meter is untouched: these are the charges before the fix.
    assert_eq!(
        (fewer_computrons, more_computrons),
        (FEWER_COMPUTRONS, MORE_COMPUTRONS)
    );
    let per_key = (more - fewer) as f64 / 1_000.0;
    assert!(
        per_key < 50.0,
        "{per_key} allocations per novel string key; the install pass is back"
    );
}

#[test]
fn a_novel_global_name_still_installs_its_intrinsic() {
    // `Reflect` is a standard global the program never names statically, so
    // the computed key interns it at runtime and the install pass must run.
    let source = "var g = this; var n = 'Ref' + 'lect'; \
                  var o = {}; o['k' + 1] = 1; typeof g[n] + ':' + typeof g[n].ownKeys";
    let (code, symbols) = ironhorse_compile::compile_atoms(source).unwrap();
    let result = std::thread::Builder::new()
        .stack_size(ironhorse_vm::NATIVE_STACK_BYTES)
        .spawn(move || {
            let mut machine = Interp::new();
            machine.set_source_compiler(std::rc::Rc::new(TestCompiler));
            machine.link_intrinsics(&parse_symbols(&symbols));
            let outcome = machine.run(&code);
            assert!(outcome.completed, "{:?}", outcome.halt);
            outcome.result
        })
        .unwrap()
        .join()
        .unwrap();
    assert_eq!(result, "object:function");
}

const FEWER_COMPUTRONS: u64 = 23_550;
const MORE_COMPUTRONS: u64 = 47_063;
