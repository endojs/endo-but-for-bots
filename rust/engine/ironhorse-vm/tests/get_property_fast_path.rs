//! `GET_PROPERTY` answers a read of an own data property of an ordinary
//! receiver from its slot, before the side-table arms of
//! `dispatch_get_property` and the `[[Get]]` walk behind them.
//!
//! The semantics table pins each row's result and `meter_index()` as they
//! were before the fast path: the reads it answers, and the neighbors it must
//! leave to the slow path (accessors, inherited properties, Proxy traps, and
//! the exotic arms that answer ahead of an own slot of the same name). The
//! cost test pins the gain: a loop that reads `o.a` stays close to the same
//! loop adding a constant.
mod common;
use common::TestCompiler;

use ironhorse_vm::{parse_symbols, Interp};
use std::time::Instant;

fn run(source: &str) -> (String, u64, f64) {
    let source = source.to_string();
    std::thread::Builder::new()
        .stack_size(ironhorse_vm::NATIVE_STACK_BYTES)
        .spawn(move || {
            let (code, symbols) = ironhorse_compile::compile_atoms(&source).unwrap();
            let mut machine = Interp::new();
            machine.set_source_compiler(std::rc::Rc::new(TestCompiler));
            machine.link_intrinsics(&parse_symbols(&symbols));
            let start = Instant::now();
            let outcome = machine.run(&code);
            let elapsed = start.elapsed().as_secs_f64();
            assert!(outcome.completed, "{:?}\n  {source}", outcome.halt);
            (outcome.result, machine.meter_index(), elapsed)
        })
        .unwrap()
        .join()
        .unwrap()
}

#[test]
fn own_data_reads_and_their_neighbors_keep_their_answers_and_computrons() {
    let cases: &[(&str, &str, &str, u64)] = &[
        ("own_data", "var o = { a: 1 }; o.a", "1", 1772104),
        (
            "own_accessor",
            "var o = { get a() { return 2; } }; o.a",
            "2",
            2544992,
        ),
        (
            "inherited_data",
            "var p = { a: 3 }; var o = Object.create(p); o.a",
            "3",
            2788704,
        ),
        ("array_length", "var a = [1, 2, 3]; a.length", "3", 2853408),
        ("string_wrapper_length", "new String('ab').length", "2", 968496),
        (
            "function_length_name",
            "var f = function f(a, b) {}; f.length + ':' + f.name",
            "2:f",
            2201096,
        ),
        (
            "proxy_over_own",
            "var n = 0; var t = { a: 1 }; var p = new Proxy(t, { get(o, k) { n++; return 9; } }); p.a + ':' + p.a + ':' + n",
            "9:9:2",
            7495144,
        ),
        (
            "defined_function_length",
            "var f = function (a) {}; Object.defineProperty(f, 'length', { value: 7 }); f.length",
            "7",
            3626080,
        ),
        (
            "frozen",
            "var o = Object.freeze({ a: 4 }); o.a",
            "4",
            2247776,
        ),
        (
            "symbol_key",
            "var s = Symbol('k'); var o = {}; o[s] = 5; o[s]",
            "5",
            3182432,
        ),
        (
            "interned_index",
            "var o = {}; o[3] = 6; o['3']",
            "6",
            2279800,
        ),
        (
            "regexp_own_source",
            "var r = /ab/g; Object.defineProperty(r, 'source', { value: 'own' }); r.source + ':' + r.lastIndex",
            "ab:0",
            4095616,
        ),
        (
            "array_own_slot",
            "var a = [1]; a.x = 8; a.x + ':' + a.length",
            "8:1",
            2919408,
        ),
        (
            "function_own_slot",
            "function g() {} g.x = 9; g.x",
            "9",
            2118752,
        ),
        (
            "local_loop",
            "function f() { var o = { a: 1, b: 2 }; var t = 0; for (var i = 0; i < 100; i++) { t = t + o.a + o.b; } return t; } f()",
            "300",
            115940128,
        ),
    ];
    let mut failures = Vec::new();
    for (name, source, expected, meter) in cases {
        let (result, actual, _) = run(source);
        if result != *expected || actual != *meter {
            failures.push(format!(
                "{name}: result {result:?} (want {expected:?}), meter_index {actual} (want {meter})"
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// About 1.8x before the fast path on the measuring host and about 1.2x
/// after; the bound is loose for a shared host. Release only: a debug build
/// spends its time elsewhere.
#[test]
fn an_own_data_read_costs_little_more_than_a_constant() {
    if cfg!(debug_assertions) {
        eprintln!("skipped: the cost bound is for a release build");
        return;
    }
    let loop_of = |body: &str| {
        format!(
            "function f() {{ var o = {{ a: 1 }}; var t = 0; for (var i = 0; i < 200000; i++) {{ {body} }} return t; }} f()"
        )
    };
    let property = loop_of("t = t + o.a;");
    let constant = loop_of("t = t + 1;");
    let best = |source: &str| {
        let mut times = Vec::new();
        for _ in 0..7 {
            let (result, _, elapsed) = run(source);
            assert_eq!(result, "200000");
            times.push(elapsed);
        }
        times.sort_by(f64::total_cmp);
        times[0]
    };
    let ratio = best(&property) / best(&constant);
    eprintln!("own data read loop / constant loop = {ratio:.3}");
    assert!(
        ratio < 1.4,
        "own data read loop is {ratio:.3}x the constant loop"
    );
}
