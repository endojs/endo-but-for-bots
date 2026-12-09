//! Reading or writing a private field that is there must not allocate: the
//! field's debug name is a decoded `String`, and only the `TypeError` of a
//! failed access needs it. `dispatch_get_private` and `dispatch_set_private`
//! once built that name before every access and dropped it on success, two
//! allocations each.
//!
//! This binary's global allocator counts the allocations `Interp::run` makes
//! on the running thread. A loop over private elements must allocate no more
//! than the same loop over ordinary properties, plus a small constant. A
//! second test runs every failing access and checks its message, so the
//! names built late are still the right ones.
//!
//! The counting allocator is this binary's only `unsafe`, as in
//! `teardown_allocation.rs`: [`GlobalAlloc`] cannot be implemented without
//! it. It forwards every call to [`System`] unchanged.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use ironhorse_vm::{Halt, Interp};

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

const STEPS: usize = 10_000;

/// Compile `source`, then count the allocations of running it. The result
/// must be `expected`.
fn run_allocations(source: &str, expected: &str) -> usize {
    let (code, names) = ironhorse_compile::compile_atoms(source).expect("compiles");
    let mut machine = Interp::new();
    machine.link_intrinsics(&ironhorse_vm::parse_symbols(&names));
    let mut outcome = None;
    let allocations = allocations_in(|| outcome = Some(machine.run(&code)));
    let outcome = outcome.expect("ran");
    assert!(
        matches!(outcome.halt, Halt::Return),
        "{source}: {:?}",
        outcome.halt
    );
    assert_eq!(outcome.result, expected, "{source}");
    allocations
}

#[test]
fn private_field_and_method_access_does_not_allocate() {
    let private = format!(
        "class C {{ #x = 0; #m() {{ return this.#x; }} \
         run(n) {{ for (let i = 0; i < n; i++) {{ this.#x = this.#x + 1; this.#m(); }} return this.#x; }} }} \
         new C().run({STEPS})"
    );
    // `#m` closes over the class's brand, and calling a function that closes
    // over a variable allocates; the control's `m` closes over `k` to match.
    let control = format!(
        "let k = 0; class C {{ x = 0; m() {{ return this.x + k; }} \
         run(n) {{ for (let i = 0; i < n; i++) {{ this.x = this.x + 1; this.m(); }} return this.x; }} }} \
         new C().run({STEPS})"
    );
    let expected = STEPS.to_string();
    let private_allocations = run_allocations(&private, &expected);
    let control_allocations = run_allocations(&control, &expected);
    // Each step reads `#x` three times, writes it once and reads `#m` once:
    // five private accesses, which once allocated at least ten times.
    assert!(
        private_allocations <= control_allocations + 64,
        "{STEPS} steps over private elements allocated {private_allocations} times, \
         the same steps over ordinary properties {control_allocations}"
    );
}

#[test]
fn failed_private_access_names_the_field() {
    for (body, expected) in [
        // A receiver without the brand, and a primitive one.
        (
            "class C { #x; static f(o) { return o.#x; } }; C.f({})",
            "get #x: undefined private property",
        ),
        (
            "class C { #x; static f(o) { return o.#x; } }; C.f(1)",
            "get #x: undefined private property",
        ),
        (
            "class C { #x; static f(o) { return o.#x; } }; C.f(null)",
            "cannot coerce null to object",
        ),
        // An accessor with no getter.
        (
            "class C { set #x(v) {} static f(o) { return o.#x; } }; C.f(new C)",
            "get #x: undefined private property",
        ),
        (
            "class C { #x; static f(o) { o.#x = 1; } }; C.f(1)",
            "set #x: undefined private property",
        ),
        (
            "class C { #x; static f(o) { o.#x = 1; } }; C.f(undefined)",
            "cannot coerce undefined to object",
        ),
        // A method cannot be assigned.
        (
            "class C { #x() {} static f(o) { o.#x = 1; } }; C.f(new C)",
            "set #x: not writable",
        ),
        // An accessor with no setter.
        (
            "class C { get #x() { return 1; } static f(o) { o.#x = 1; } }; C.f(new C)",
            "set #x: undefined private property",
        ),
        (
            "class C { #x; static f(o) { o.#x = 1; } }; C.f({})",
            "set #x: undefined private property",
        ),
        // The name is the field's own, not the first private name's.
        (
            "class C { #a; #long_name; static f(o) { return o.#long_name; } }; C.f({})",
            "get #long_name: undefined private property",
        ),
    ] {
        let source = format!("try {{ {body}; 'no throw' }} catch (e) {{ String(e) }}");
        run_allocations(&source, &format!("TypeError: {expected}"));
    }
}
