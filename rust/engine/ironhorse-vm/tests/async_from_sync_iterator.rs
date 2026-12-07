//! `for await` and an async generator's `yield*` over an operand with a
//! `Symbol.iterator` and no `Symbol.asyncIterator` drive the sync iterator
//! through %AsyncFromSyncIteratorPrototype% (ES2025 27.1.6): each step's
//! `value` is awaited, and a rejected `value` closes the sync iterator.
use ironhorse_vm::{parse_symbols, Interp};

fn run(source: &str) -> String {
    let mut vm = Interp::new();
    let (code, symbols) = ironhorse_compile::compile_atoms(source).unwrap();
    let code = vm.relink_crank(&code, &parse_symbols(&symbols)).unwrap();
    let out = vm.run(&code);
    assert!(out.completed, "{:?}", out.halt);
    let (code, symbols) = ironhorse_compile::compile_atoms("log.join()").unwrap();
    let code = vm.relink_crank(&code, &parse_symbols(&symbols)).unwrap();
    vm.run(&code).result
}

const SYNC_ONLY: &str = "
    var log = [];
    function syncOnly(value) {
      return {
        [Symbol.iterator]() {
          return {
            next() { return { value: value, done: false }; },
            return() { log.push('closed'); return {}; }
          };
        }
      };
    }
";

#[test]
fn yield_star_delegates_to_a_sync_only_iterable() {
    let source = format!(
        "{SYNC_ONLY}
         async function* g() {{ yield* syncOnly(1); }}
         g().next().then(
           function (r) {{ log.push('value:' + r.value, 'done:' + r.done); }},
           function (e) {{ log.push('rejected:' + e); }});"
    );
    assert_eq!(run(&source), "value:1,done:false");
}

#[test]
fn yield_star_closes_the_sync_iterator_on_a_rejected_value() {
    let source = format!(
        "{SYNC_ONLY}
         var reason = {{ toString() {{ return 'reason'; }} }};
         async function* g() {{ yield* syncOnly(Promise.reject(reason)); }}
         g().next().then(
           function (r) {{ log.push('fulfilled'); }},
           function (e) {{ log.push('rejected:' + (e === reason)); }});"
    );
    assert_eq!(run(&source), "closed,rejected:true");
}

#[test]
fn for_await_closes_the_sync_iterator_on_a_rejected_value() {
    let source = format!(
        "{SYNC_ONLY}
         var reason = {{}};
         (async function () {{
           for await (var x of syncOnly(Promise.reject(reason))) {{ log.push('body'); }}
         }})().then(
           function () {{ log.push('fulfilled'); }},
           function (e) {{ log.push('rejected:' + (e === reason)); }});"
    );
    assert_eq!(run(&source), "closed,rejected:true");
}

#[test]
fn for_await_unwraps_each_value() {
    let source = format!(
        "{SYNC_ONLY}
         (async function () {{
           for await (var x of syncOnly(Promise.resolve(7))) {{ log.push('x:' + x); break; }}
         }})().then(function () {{ log.push('end'); }});"
    );
    assert_eq!(run(&source), "x:7,closed,end");
}

/// test262 `for-await-of/ticks-with-sync-iter-resolved-promise-and-constructor-lookup.js`:
/// one `constructor` read for the wrapper's PromiseResolve and one for the
/// loop's Await per step, and two ticks per step.
#[test]
fn for_await_over_an_array_takes_the_specified_ticks() {
    let source = "
        var log = [];
        async function f() {
          var p = Promise.resolve(0);
          log.push('pre');
          for await (var x of [p]) { log.push('loop'); }
          log.push('post');
        }
        Promise.resolve(0)
          .then(function () { log.push('tick 1'); })
          .then(function () { log.push('tick 2'); })
          .then(function () { log.push('tick 3'); })
          .then(function () { log.push('tick 4'); });
        Object.defineProperty(Promise.prototype, 'constructor', {
          get() { log.push('constructor'); return Promise; },
          configurable: true,
        });
        f();
    ";
    assert_eq!(
        run(source),
        "pre,constructor,constructor,tick 1,tick 2,loop,constructor,tick 3,tick 4,post"
    );
}
