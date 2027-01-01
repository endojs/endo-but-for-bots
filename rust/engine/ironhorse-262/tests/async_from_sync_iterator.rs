//! `for await` and an async generator's `yield*` over a sync iterator drive
//! it through an `%AsyncFromSyncIteratorPrototype%` wrapper: each step's
//! value is unwrapped through a promise, a rejected value closes the sync
//! iterator, `return` is looked up with GetMethod (so `null` means absent),
//! and a `throw` the sync iterator lacks closes it and rejects with a
//! TypeError. Each snippet runs on both engines and inspects a global after
//! the microtask drain.

use ironhorse_262::{dual_run_async, Agreement};

fn assert_async_signal(source: &str, expected: &str) {
    let run = dual_run_async(source, "g").expect("XS oracle machine");
    assert_eq!(run.run.agreement, Agreement::BothComplete, "{:?}", run.run);
    assert!(run.run.result_agrees, "{:?}", run.run);
    assert_eq!(run.ironhorse_signal.as_deref(), Some(expected), "{source}");
}

#[test]
fn for_await_unwraps_sync_promise_values() {
    assert_async_signal(
        "var g=''; async function f(){for await (var x of [Promise.resolve(1), 2]) g+=x;} \
         f(); undefined",
        "12",
    );
}

#[test]
fn for_await_break_treats_a_null_return_as_absent() {
    assert_async_signal(
        "var g=''; var it={[Symbol.iterator](){return this}, \
         next(){return {value:1, done:false}}, \
         get return(){g+='r'; return null}}; \
         async function f(){for await (var x of it){g+=x; break} g+='d'} \
         f().catch(function(e){g+='!'+e}); undefined",
        "1rd",
    );
}

#[test]
fn for_await_closes_the_sync_iterator_on_a_rejected_value() {
    assert_async_signal(
        "var g=''; var it={[Symbol.iterator](){return this}, \
         next(){return {value:Promise.reject('no'), done:false}}, \
         return(){g+='c'; return {}}}; \
         async function f(){try{for await (var x of it) g+=x;}catch(e){g+=e}} \
         f(); undefined",
        "cno",
    );
}

#[test]
fn yield_star_unwraps_sync_promise_values() {
    assert_async_signal(
        "var g=''; async function* f(){yield* [Promise.resolve('a'), 'b']} \
         async function c(){for await (var x of f()) g+=x;} c(); undefined",
        "ab",
    );
}

#[test]
fn yield_star_throw_without_a_sync_throw_closes_and_rejects() {
    assert_async_signal(
        "var g=''; var it={[Symbol.iterator](){return this}, \
         next(){return {value:1, done:false}}, \
         return(){g+='c'; return {}}}; \
         async function* f(){yield* it} var i=f(); \
         i.next().then(function(r){g+=r.value; return i.throw(new Error('x'))}) \
         .then(function(){g+='?'}, function(e){g+=e.constructor.name}); undefined",
        "1cTypeError",
    );
}

#[test]
fn yield_star_return_passes_its_value_to_the_sync_return() {
    assert_async_signal(
        "var g=''; var it={[Symbol.iterator](){return this}, \
         next(){return {value:1, done:false}}, \
         return(v){g+='r'+arguments.length+v; return {value:Promise.resolve('z'), done:true}}}; \
         async function* f(){yield* it} var i=f(); \
         i.next().then(function(){return i.return('q')}) \
         .then(function(r){g+=':'+r.value+r.done}); undefined",
        "r1q:ztrue",
    );
}
