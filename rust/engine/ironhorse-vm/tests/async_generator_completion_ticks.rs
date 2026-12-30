//! An async generator's completion settles its request without an Await of
//! its own (AsyncGeneratorStart, ES2024 27.6.3.2): `return expr;` awaits
//! `expr` in the body, a `return` resumption at a `yield` awaits the sent
//! value there, and a bare `return;` or the body's end returns `undefined`
//! unawaited. Expected orders match the pinned XS oracle and test262
//! `language/statements/async-generator/return-undefined-implicit-and-explicit.js`
//! and `yield-return-then-getter-ticks.js`.
use ironhorse_vm::{parse_symbols, Interp};

fn run(source: &str) -> String {
    let mut vm = Interp::new();
    let (code, symbols) = ironhorse_compile::compile_atoms(source).unwrap();
    let code = vm.relink_crank(&code, &parse_symbols(&symbols)).unwrap();
    let out = vm.run(&code);
    assert!(out.completed, "{:?}", out.halt);
    let (code, symbols) = ironhorse_compile::compile_atoms("trace.join()").unwrap();
    let code = vm.relink_crank(&code, &parse_symbols(&symbols)).unwrap();
    vm.run(&code).result
}

const TICKS: &str = "var trace = [];
    Promise.resolve(0)
      .then(function () { trace.push('tick 1'); })
      .then(function () { trace.push('tick 2'); })
      .then(function () { trace.push('tick 3'); });";

#[test]
fn implicit_and_bare_return_settle_before_an_explicit_one() {
    assert_eq!(
        run(&[
            TICKS,
            "async function* g1() {}
             async function* g2() { return; }
             async function* g3() { return undefined; }
             g1().next().then(function () { trace.push('g1'); });
             g2().next().then(function () { trace.push('g2'); });
             g3().next().then(function () { trace.push('g3'); });",
        ]
        .join("\n")),
        "tick 1,g1,g2,tick 2,g3,tick 3"
    );
}

#[test]
fn return_resumption_at_a_yield_awaits_its_value_once() {
    assert_eq!(
        run(&[
            TICKS,
            "async function* f() { trace.push('start'); yield 1; trace.push('never'); }
             var it = f();
             it.next();
             it.return({ get then() { trace.push('get then'); } });",
        ]
        .join("\n")),
        "start,tick 1,get then,tick 2,tick 3"
    );
}

#[test]
fn explicit_return_value_still_resolves_through_the_body_await() {
    assert_eq!(
        run("var trace = [];
             async function* g() { return Promise.resolve(7); }
             g().next().then(function (r) { trace.push(r.value, r.done); });"),
        "7,true"
    );
}
