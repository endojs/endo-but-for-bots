//! A store-backed wake does not boot a machine. `Interp::begin_restore`
//! copies a per-thread boot template with near-empty arenas, which the restore
//! then fills, so starting a restore allocates well under what one
//! `Interp::new()` does. When `begin_restore` booted, every wake paid for a
//! whole boot and then for the restore on top of it.
//!
//! The wake's own work (opening the store, the lazy arenas, the side tables)
//! allocates more than a boot on the `wake_latency_bench` heap, so the
//! whole wake is measured and printed, and the bound is on the step that
//! booted.
//!
//! The counting allocator is this binary's only `unsafe`, as in
//! `ironhorse-vm/tests/teardown_allocation.rs`: [`GlobalAlloc`] cannot be
//! implemented without it. It forwards every call to [`System`] unchanged.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use ironhorse_snapshot::machine::{begin_store_session, resume_from_store, resume_from_store_lazy};
use ironhorse_snapshot::store::MemoryStore;
use ironhorse_snapshot::Signature;
use ironhorse_vm::{parse_symbols, Interp};

/// Forwards to [`System`], counting the bytes the calling thread asks for
/// while that thread is in [`bytes_in`].
struct CountingAllocator;

thread_local! {
    /// `Some(bytes)` while this thread's allocations are being counted. A
    /// const-initialized `Cell` needs no lazy initialization and no
    /// destructor, so reading it never allocates.
    static COUNTED: Cell<Option<usize>> = const { Cell::new(None) };
}

fn note_allocation(bytes: usize) {
    // `try_with`: a thread being torn down may allocate after its locals.
    let _ = COUNTED.try_with(|counted| {
        if let Some(count) = counted.get() {
            counted.set(Some(count + bytes));
        }
    });
}

// SAFETY: every method forwards its arguments to `System` unchanged, so each
// upholds the `GlobalAlloc` contract exactly as `System` does. Counting only
// touches a thread-local `Cell`, which never allocates or unwinds.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        note_allocation(layout.size());
        System.alloc(layout)
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        note_allocation(layout.size());
        System.alloc_zeroed(layout)
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        note_allocation(new_size);
        System.realloc(ptr, layout, new_size)
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        System.dealloc(ptr, layout)
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

/// How many bytes `f` asks the allocator for on this thread.
fn bytes_in<T>(f: impl FnOnce() -> T) -> (usize, T) {
    COUNTED.set(Some(0));
    let value = f();
    (COUNTED.replace(None).expect("the count was armed"), value)
}

fn sig() -> Signature {
    Signature::new("ironhorse-worker-v1")
}

fn compile(source: &str) -> (Vec<u8>, Vec<ironhorse_vm::SymbolName>) {
    let (bytecode, symbols) = ironhorse_compile::compile_atoms(source).expect("fixture compiles");
    (bytecode, parse_symbols(&symbols))
}

const WAKES: usize = 21;

#[test]
fn a_store_backed_wake_allocates_less_than_a_boot() {
    // The `wake_latency_bench` heap: 60,000 objects and a multi-extent
    // string space, then a wake crank touching one global.
    let build = "var last = { v: 0 }; var t = 0; var i = 0; var s = 'x'; \
                 for (i = 0; i < 60000; i = i + 1) { last = { v: i }; } \
                 for (i = 0; i < 13; i = i + 1) { s = s + s; } t = 7;";
    let wake = "var last; var i; var s; t + 1";
    let (b1, names) = compile(build);
    let (b2, _) = compile(wake);

    let store = Rc::new(RefCell::new(MemoryStore::new()));
    let mut m = Interp::new();
    m.link_intrinsics(&names);
    assert!(m.run(&b1).completed);
    drop(
        begin_store_session(m, &sig(), &mut *store.borrow_mut())
            .map_err(|(_, e)| e)
            .unwrap(),
    );

    let (boot, booted) = bytes_in(Interp::new);
    drop(booted);

    // The first wake on a thread boots its template once.
    drop(resume_from_store_lazy(store.clone(), &sig()).unwrap());

    let mut lazy = Vec::with_capacity(WAKES);
    for _ in 0..WAKES {
        let (bytes, mut session) =
            bytes_in(|| resume_from_store_lazy(store.clone(), &sig()).unwrap());
        assert_eq!(session.machine_mut().run(&b2).result, "8");
        lazy.push(bytes);
    }
    for _ in 0..WAKES {
        let mut session = resume_from_store(&*store.borrow(), &sig()).unwrap();
        assert_eq!(session.machine_mut().run(&b2).result, "8");
    }
    let most = lazy.iter().copied().max().unwrap();
    let (begin, session) = bytes_in(Interp::begin_restore);
    drop(session);
    println!(
        "Interp::new: {boot} bytes; begin_restore: {begin} bytes; lazy wake: at most {most} bytes"
    );
    assert!(
        begin * 2 < boot,
        "begin_restore allocated {begin} bytes, not under half of one boot's {boot}"
    );
}
