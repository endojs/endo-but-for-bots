//! `GET_VARIABLE`/`SET_VARIABLE` read and write an own data property of the
//! global object through the `global_props` index, without the full
//! `[[Get]]`/`[[Set]]` walk. Every other binding (an accessor, a non-writable
//! or frozen global, a compartment lexical, an inherited or deleted name, a
//! `with` object) takes the walk as before. The semantic table pins each
//! result and meter reading, recorded before the fast path existed; the cost
//! test pins the fast path itself.
mod common;
use common::TestCompiler;

use ironhorse_vm::{parse_symbols, Interp};
use std::time::Instant;

/// Run `source` on a fresh machine and answer its result and meter reading.
fn run(source: &str) -> (String, u64) {
    std::thread::Builder::new()
        .stack_size(ironhorse_vm::NATIVE_STACK_BYTES)
        .spawn({
            let source = source.to_string();
            move || {
                let (code, symbols) = ironhorse_compile::compile_atoms(&source).unwrap();
                let mut machine = Interp::new();
                machine.set_source_compiler(std::rc::Rc::new(TestCompiler));
                machine.link_intrinsics(&parse_symbols(&symbols));
                let outcome = machine.run(&code);
                assert!(outcome.completed, "{source}: {:?}", outcome.halt);
                (outcome.result, machine.meter_index())
            }
        })
        .unwrap()
        .join()
        .unwrap()
}

const CASES: &[(&str, &str, &str, u64)] = &[
    (
        "plain global read and write",
        "var x = 1; x = x + 41; x",
        "42",
        1_689_392,
    ),
    (
        "global written from a function",
        "var c = 0; function f() { c = c + 1; return c; } f(); f(); c",
        "2",
        4_658_296,
    ),
    (
        "sloppy assignment creates a global",
        "fresh = 3; fresh = fresh + 1; fresh",
        "4",
        1_427_248,
    ),
    (
        "accessor global, sloppy",
        "var log = []; Object.defineProperty(globalThis, 'g', { get() { log.push('get'); return 5; }, set(v) { log.push('set' + v); }, configurable: true }); g = g + 1; log.join()",
        "get,set6",
        7_759_808,
    ),
    (
        "accessor global, strict",
        "'use strict'; var log = []; Object.defineProperty(globalThis, 'g', { get() { log.push('get'); return 5; }, set(v) { log.push('set' + v); }, configurable: true }); g = g + 1; log.join()",
        "get,set6",
        7_890_912,
    ),
    (
        "getter-only global, sloppy write is silent",
        "Object.defineProperty(globalThis, 'g', { get() { return 5; }, configurable: true }); g = 6; g",
        "5",
        3_494_720,
    ),
    (
        "getter-only global, strict write throws",
        "'use strict'; Object.defineProperty(globalThis, 'g', { get() { return 5; }, configurable: true }); var r; try { g = 6; r = 'none'; } catch (e) { r = e.name; } r + ',' + g",
        "TypeError,5",
        6_429_160,
    ),
    (
        "data global turned accessor",
        "globalThis.v = 1; v = v + 1; Object.defineProperty(globalThis, 'v', { get() { return 9; }, set(x) {} }); v = 3; v",
        "9",
        5_184_864,
    ),
    (
        "accessor global turned data",
        "Object.defineProperty(globalThis, 'v', { get() { return 9; }, configurable: true, enumerable: true }); Object.defineProperty(globalThis, 'v', { value: 1, writable: true }); v = v + 1; v",
        "2",
        5_625_960,
    ),
    (
        "non-writable global, sloppy write is silent",
        "Object.defineProperty(globalThis, 'n', { value: 1, writable: false }); n = 2; n",
        "1",
        2_935_360,
    ),
    (
        "non-writable global, strict write throws",
        "'use strict'; Object.defineProperty(globalThis, 'n', { value: 1, writable: false }); var r; try { n = 2; r = 'none'; } catch (e) { r = e.name; } r + ',' + n",
        "TypeError,1",
        5_869_800,
    ),
    (
        "frozen global object, sloppy write is silent",
        "var x = 1; Object.freeze(globalThis); x = 2; x",
        "1",
        3_331_928,
    ),
    (
        "frozen global object, strict write throws",
        "'use strict'; var x = 1; var out = { r: 'none' }; Object.freeze(globalThis); try { x = 2; } catch (e) { out.r = e.name; } out.r + ',' + x",
        "TypeError,1",
        7_103_048,
    ),
    (
        "deleted global",
        "globalThis.d = 1; d = d + 1; delete globalThis.d; var r; try { d; r = 'none'; } catch (e) { r = e.name; } r + ',' + typeof d",
        "ReferenceError,undefined",
        4_820_400,
    ),
    (
        "deleted then recreated global",
        "globalThis.d = 1; delete globalThis.d; globalThis.d = 5; d = d + 1; d",
        "6",
        2_017_608,
    ),
    (
        "undeclared name",
        "var r; try { nope; r = 'none'; } catch (e) { r = e.name; } r + ',' + typeof nope",
        "ReferenceError,undefined",
        3_738_520,
    ),
    (
        "inherited name",
        "typeof toString",
        "function",
        673_048,
    ),
    (
        "with object shadows a global",
        "var w = 1; var o = { w: 2 }; with (o) { w = w + 10; } w + ',' + o.w",
        "1,12",
        3_968_728,
    ),
    (
        "compartment lexical shadows a global",
        "var c = new Compartment({ globals: { foo: 1, bar: 10 }, globalLexicals: { bar: 100 } }); var first = c.evaluate('bar = bar + foo++'); [first, c.evaluate('bar'), c.evaluate('foo'), c.globalThis.bar].join()",
        "101,101,2,10",
        18_879_168,
    ),
    (
        "compartment global read and write",
        "var c = new Compartment({ globals: { foo: 1 } }); c.evaluate('foo = foo + 1; foo = foo * 3'); c.globalThis.foo",
        "6",
        8_736_960,
    ),
];

#[test]
fn global_variable_semantics_and_metering_are_unchanged() {
    let mut failures = Vec::new();
    for &(name, source, result, meter) in CASES {
        let actual = run(source);
        println!("{name}: {actual:?}");
        if actual != (result.to_string(), meter) {
            failures.push(format!(
                "{name}: expected ({result:?}, {meter}), got {actual:?}"
            ));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// Seconds of the fastest of five runs of `source`.
fn fastest(source: &str, expected: &str) -> f64 {
    let (code, symbols) = ironhorse_compile::compile_atoms(source).unwrap();
    let symbols = parse_symbols(&symbols);
    let mut best = f64::INFINITY;
    for _ in 0..5 {
        let mut machine = Interp::new();
        machine.link_intrinsics(&symbols);
        let start = Instant::now();
        let outcome = machine.run(&code);
        best = best.min(start.elapsed().as_secs_f64());
        assert!(outcome.completed, "{:?}", outcome.halt);
        assert_eq!(outcome.result, expected);
    }
    best
}

/// The walk made the global loop about four times the local one on the host
/// this was written on; the fast path brings it under two. The bound leaves
/// room for a shared host.
#[test]
#[cfg_attr(debug_assertions, ignore = "a timing ratio; run with --release")]
fn a_global_loop_costs_well_under_its_old_multiple_of_a_local_one() {
    let global = fastest(
        "var t = 0; var i; for (i = 0; i < 200000; i = i + 1) { t = t + i; } t",
        "19999900000",
    );
    let local = fastest(
        "(function () { var t = 0; var i; for (i = 0; i < 200000; i = i + 1) { t = t + i; } return t; })()",
        "19999900000",
    );
    let ratio = global / local;
    println!("global {global:.6}s local {local:.6}s ratio {ratio:.3}");
    assert!(ratio < 2.5, "global loop is {ratio:.3}x the local one");
}
