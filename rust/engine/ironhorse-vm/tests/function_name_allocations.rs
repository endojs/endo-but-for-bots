//! Naming an anonymous function from the key it is defined under
//! (`Interp::name_defined_function`) builds the name's `String` straight from
//! the key's UTF-16 units. It used to re-encode them as CESU-8 through
//! `SymbolName::from_units` and decode them back through `SymbolName`'s
//! `Display`, one formatter call per character: two more allocations, and
//! the `String`'s growth, on every closure a maker defines.
//!
//! This binary's global allocator counts the allocations a run makes, armed
//! only around `Interp::run` on the running thread. A program defining 2,000
//! object literals whose property holds an anonymous function expression,
//! which `name_defined_function` names, is compared with a control whose
//! function expression sits behind a comma, which is not an anonymous
//! function definition, so the function is created the same way and left
//! unnamed. The difference per definition is the naming's cost.
//!
//! The counting allocator is this binary's only `unsafe`: [`GlobalAlloc`]
//! cannot be implemented without it. It forwards every call to [`System`]
//! unchanged, as in `teardown_allocation.rs`.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use ironhorse_compile::compile_atoms;
use ironhorse_vm::{parse_symbols_checked, Interp};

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

const DEFINITIONS: usize = 2_000;

/// Compile and link `source`, then count the allocations its run makes and
/// return them with the completion value.
fn run_counted(source: &str) -> (usize, String) {
    let (bytecode, symbols) = compile_atoms(source).unwrap();
    let mut vm = Interp::new();
    vm.link_intrinsics(&parse_symbols_checked(&symbols).unwrap());
    COUNTED.set(Some(0));
    let out = vm.run(&bytecode);
    let allocations = COUNTED.replace(None).expect("the count was armed");
    assert!(out.completed, "{source}: {:?}", out.halt);
    (allocations, out.result)
}

fn run(source: &str) -> String {
    run_counted(source).1
}

/// Each definition copies an interned key's units out of its `SymbolName`
/// (two allocations for `getId`, as the collected `Vec` grows), gathers them
/// with the prefix, encodes the big-endian name chunk and builds the name's
/// `String` at its final size: five allocations. The round trip through
/// `SymbolName` made six, its CESU-8 buffer being the sixth.
const NAMING_ALLOCATIONS: usize = 5;

/// What the two programs differ by once, whatever the number of definitions:
/// the named program interns and spells `getId` a few more times.
const FIXED_ALLOWANCE: usize = 64;

#[test]
fn naming_a_defined_function_allocates_no_round_trip() {
    let loop_over = |property: &str| {
        format!(
            "let last; for (let i = 0; i < {DEFINITIONS}; i++) {{ last = {{ getId: {property} }}; }} \
             String(last.getId.name)"
        )
    };
    let (named, named_name) = run_counted(&loop_over("function () {}"));
    let (control, control_name) = run_counted(&loop_over("(0, function () {})"));
    assert_eq!(named_name, "getId");
    assert_eq!(control_name, "");
    let extra = named.saturating_sub(control);
    assert!(
        extra <= NAMING_ALLOCATIONS * DEFINITIONS + FIXED_ALLOWANCE,
        "naming {DEFINITIONS} functions made {extra} allocations beyond the control \
         ({named} against {control}), more than {NAMING_ALLOCATIONS} per definition"
    );
}

#[test]
fn a_defined_function_keeps_its_name_for_every_key_form() {
    // A plain key, an accessor prefix and an index key.
    assert_eq!(run("({ getId() {} }).getId.name"), "getId");
    assert_eq!(
        run("Object.getOwnPropertyDescriptor({ get x() { return 1; } }, 'x').get.name"),
        "get x"
    );
    assert_eq!(
        run("Object.getOwnPropertyDescriptor({ set x(v) {} }, 'x').set.name"),
        "set x"
    );
    assert_eq!(run("({ 7: () => 0 })[7].name"), "7");
    // A symbol key names the function after its description, bracketed.
    assert_eq!(
        run("const s = Symbol('tag'); ({ [s]() {} })[s].name"),
        "[tag]"
    );
    // A non-BMP key, plain and as an accessor.
    assert_eq!(
        run("({ ['\\u{1F600}']() {} })['\\u{1F600}'].name === '\\u{1F600}'"),
        "true"
    );
    assert_eq!(
        run(
            "Object.getOwnPropertyDescriptor({ get ['\\u{1F600}']() { return 1; } }, \
             '\\u{1F600}').get.name === 'get \\u{1F600}'"
        ),
        "true"
    );
    // A lone surrogate survives in the name's units.
    assert_eq!(
        run("const n = ({ '\\uD800x'() {} })['\\uD800x'].name; \
             String(n === '\\uD800x' && n.length === 2 && n.charCodeAt(0) === 0xD800)"),
        "true"
    );
}

#[test]
fn a_stack_frame_spells_the_defined_name_as_display_did() {
    // The frame names an error captures come from the name built here. A
    // lone surrogate is written `\\uXXXX`, as `SymbolName`'s `Display` writes
    // it; a non-BMP character is written as itself.
    assert_eq!(
        run("({ '\\uD800x'() { return new Error('e').stack; } })['\\uD800x']()"),
        "Error: e\n at \\ud800x ()\n at ()"
    );
    assert_eq!(
        run("({ ['\\u{1F600}']() { return new Error('e').stack; } })['\\u{1F600}']()"),
        "Error: e\n at \u{1F600} ()\n at ()"
    );
    assert_eq!(
        run("const s = Symbol('t\\uDC00'); \
             ({ get [s]() { return new Error('e').stack; } })[s]"),
        "Error: e\n at get [t\\udc00] ()\n at ()"
    );
}
