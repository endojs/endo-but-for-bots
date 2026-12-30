//! An async generator's `yield*` hands each delegate value to
//! AsyncGeneratorYield unawaited (ES2024 14.4.14): an async delegate's value
//! is yielded as it is, even a promise, and a sync delegate's is awaited once,
//! by the %AsyncFromSyncIteratorPrototype% wrapper. Expected orders match the
//! pinned XS oracle and test262
//! `language/statements/async-generator/yield-star-promise-not-unwrapped.js`
//! and `yield-star-return-then-getter-ticks.js`.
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
fn return_resumption_in_a_yield_star_awaits_the_return_value_once() {
    assert_eq!(
        run(&[
            TICKS,
            "var inner = {
               [Symbol.asyncIterator]() { return this; },
               next() { return { done: false }; },
               get return() { trace.push('get return'); }
             };
             async function* f() { trace.push('start'); yield* inner; trace.push('never'); }
             var it = f();
             it.next();
             it.return({ get then() { trace.push('get then'); } });",
        ]
        .join("\n")),
        "start,tick 1,get then,tick 2,get return,get then,tick 3"
    );
}

#[test]
fn an_async_delegate_promise_is_yielded_unwrapped() {
    assert_eq!(
        run("var trace = [];
             var p = Promise.resolve('inner');
             var inner = {
               [Symbol.asyncIterator]() { return this; },
               next() { return { done: false, value: p }; }
             };
             async function* f() { yield* inner; }
             f().next().then(function (r) { trace.push(r.value === p, r.done); });"),
        "true,false"
    );
}

#[test]
fn a_sync_delegate_promise_is_unwrapped_by_the_wrapper() {
    assert_eq!(
        run(&[
            TICKS,
            "async function* f() { yield* [Promise.resolve('v')]; }
             f().next().then(function (r) { trace.push(r.value, r.done); });",
        ]
        .join("\n")),
        "tick 1,tick 2,tick 3,v,false"
    );
}
