//! A key string minted from an interned name is built in one pass.
//!
//! A for-in loop's `next` and `property_key_slot` (behind `Object.keys`,
//! `Object.getOwnPropertyNames`, `Reflect.ownKeys` and a Proxy's `ownKeys`
//! result) turn an interned name, stored as canonical CESU-8, into a guest
//! string chunk of big-endian UTF-16. They used to go through a cloned
//! name, a byte copy, a decoded unit vector and an encoded byte vector: four
//! heap allocations per key yielded by for-in and two per key listed by
//! `Object.keys`. The name is now walked once, on the stack, straight into
//! the chunk.
//!
//! This binary's global allocator counts the allocations a run makes, and
//! the per-key cost is the slope between a 2-key and a 22-key object. The
//! key strings themselves, and the computrons each run is charged, are
//! checked against values recorded before the change.
//!
//! The counting allocator is this binary's only `unsafe`: [`GlobalAlloc`]
//! cannot be implemented without it. It forwards every call to [`System`]
//! unchanged, as in `teardown_allocation.rs`.
mod common;
use common::TestCompiler;

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use ironhorse_vm::{parse_symbols, Interp};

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

/// What one run of `source` on a fresh machine yields.
struct Run {
    result: String,
    computrons: u64,
    allocations: usize,
}

/// Run `source` on its own machine, counting only the allocations the run
/// itself makes: compiling and linking do not count.
fn run(source: String) -> Run {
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
            Run {
                result: outcome.result,
                computrons: outcome.computrons_this_run,
                allocations,
            }
        })
        .unwrap()
        .join()
        .unwrap()
}

const ROUNDS: usize = 1000;

/// An object literal with `keys` named properties, then `body` run
/// [`ROUNDS`] times over it.
fn over_object(keys: usize, body: &str) -> String {
    let properties: Vec<String> = (0..keys).map(|i| format!("k{i}: {i}")).collect();
    format!(
        "var o = {{{}}}; var c = 0; for (var i = 0; i < {ROUNDS}; i++) {{ {body} }} c",
        properties.join(", ")
    )
}

/// Allocations per key per round: the slope between a 2-key and a 22-key
/// object, which cancels what the loop costs regardless of the key count.
fn allocations_per_key(body: &str) -> f64 {
    let small = run(over_object(2, body));
    let large = run(over_object(22, body));
    assert_eq!(small.result, (2 * ROUNDS).to_string());
    assert_eq!(large.result, (22 * ROUNDS).to_string());
    (large.allocations as f64 - small.allocations as f64) / (20 * ROUNDS) as f64
}

#[test]
fn for_in_yields_a_named_key_without_intermediate_copies() {
    // 4.4 before the change: the four copies, and the visited-key set's
    // amortized growth, which remains.
    let per_key = allocations_per_key("for (var k in o) c++;");
    assert!(per_key <= 1.0, "for-in: {per_key} allocations per key");
}

#[test]
fn object_keys_lists_a_named_key_without_intermediate_copies() {
    // 5.3 before the change, of which the two intermediate vectors are
    // gone; the 3.3 that remain are spent outside the key string.
    let per_key = allocations_per_key("c += Object.keys(o).length;");
    assert!(per_key <= 3.5, "Object.keys: {per_key} allocations per key");
}

/// Keys spelled with one-, two- and three-byte CESU-8 units, NUL (CESU-8's
/// two-byte form), an astral character in an identifier and in a string (a
/// surrogate pair, two three-byte units), a lone surrogate, and a name too
/// long for the stack buffer. Each key every listing yields is rendered as
/// its code units and compared with the literal that names it.
const NAMES: &str = r#"
var o = { plain: 1, "\xe9t\xe9": 2, "中": 3, "n\u0000ul": 4, a𝑥b: 5,
  "\u{1D465}z": 6, "\uD800": 7, "lo\uDC00w": 8 };
var long = "y".repeat(200);
o[long] = 9;
var names = ["plain", "\xe9t\xe9", "中", "n\u0000ul", "a\u{1D465}b",
  "\u{1D465}z", "\uD800", "lo\uDC00w", long];
function units(k) {
  var out = [];
  for (var i = 0; i < k.length && i < 6; i++) out.push(k.charCodeAt(i).toString(16));
  return k.length + ":" + out.join(",");
}
function render(list) {
  return list.map(function (k, i) {
    return (k === names[i] ? "=" : "!") + units(k);
  }).join(" ");
}
var forIn = [];
for (var k in o) forIn.push(k);
var p = new Proxy(o, {});
[render(forIn), render(Object.keys(o)), render(Object.getOwnPropertyNames(o)),
  render(Reflect.ownKeys(o)), render(Reflect.ownKeys(p))].join("\n")
"#;

#[test]
fn key_strings_and_their_charges_are_unchanged() {
    let names = run(NAMES.to_string());
    let for_in = run(over_object(22, "for (var k in o) c++;"));
    let object_keys = run(over_object(22, "c += Object.keys(o).length;"));
    // Recorded at 0756bdbfbc, before the change.
    let listing = "=5:70,6c,61,69,6e =3:e9,74,e9 =1:4e2d =4:6e,0,75,6c =4:61,d835,dc65,62 \
=3:d835,dc65,7a =1:d800 =4:6c,6f,dc00,77 =200:79,79,79,79,79,79";
    assert_eq!(names.result, [listing; 5].join("\n"));
    assert_eq!(names.computrons, 10_333);
    assert_eq!(for_in.computrons, 800_543);
    assert_eq!(object_keys.computrons, 34_499);
}
