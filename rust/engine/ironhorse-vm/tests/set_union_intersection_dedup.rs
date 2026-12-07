//! `Set.prototype.union` and `Set.prototype.intersection` de-duplicate their
//! working list through a hashed SameValueZero index.
//!
//! Both methods used to guard every push with a linear scan of the keys kept
//! so far, so building a result of `m` keys took O(m^2) host time while the
//! meter charged O(m): a guest could buy seconds of CPU for a few hundred
//! thousand computrons. The first test pins the results (values and order)
//! over overlapping, disjoint and duplicate-yielding inputs, including the
//! keys that SameValueZero unifies (`-0` and `+0`, `NaN`, equal strings built
//! apart). The second pins the growth: quadrupling the result size must not
//! multiply the time by anything near sixteen.
mod common;
use common::TestCompiler;

use ironhorse_vm::{parse_symbols, Interp};
use std::time::Instant;

fn run(source: &str) -> (String, f64) {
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
            let seconds = start.elapsed().as_secs_f64();
            assert!(outcome.completed, "{:?}\n  {source}", outcome.halt);
            (outcome.result, seconds)
        })
        .unwrap()
        .join()
        .unwrap()
}

/// A guest prelude: `show` renders a Set's keys in iteration order, telling
/// `-0` from `+0`; `like` makes a set-like record whose `keys` yields `items`
/// as given (duplicates included) and whose `size` is `size`.
const PRELUDE: &str = r#"
function show(s) {
  var out = [];
  s.forEach(function (v) { out.push(Object.is(v, -0) ? '-0' : typeof v === 'string' ? '"' + v + '"' : String(v)); });
  return '[' + out.join(',') + ']';
}
function like(items, size) {
  return {
    size: size,
    has: function (v) { return items.indexOf(v) >= 0 || (v !== v && items.some(function (x) { return x !== x; })); },
    keys: function () {
      var i = 0;
      return { next: function () { return i < items.length ? { done: false, value: items[i++] } : { done: true, value: undefined }; } };
    }
  };
}
"#;

#[test]
fn union_and_intersection_results_keep_their_keys_and_order() {
    let cases = [
        (
            "union_overlapping",
            "show(new Set([1, 2, 3]).union(new Set([3, 4, 2, 5])))",
            "[1,2,3,4,5]",
        ),
        (
            "union_disjoint",
            "show(new Set([1, 2]).union(new Set([3, 4])))",
            "[1,2,3,4]",
        ),
        (
            "union_duplicate_yielding_keys",
            "show(new Set([1]).union(like([2, 2, 1, 3, 2, 3], 6)))",
            "[1,2,3]",
        ),
        (
            "union_same_value_zero",
            "show(new Set([0, NaN]).union(like([-0, NaN, 0 / 0, 'ab', 'a' + 'b', 'ab'], 6)))",
            r#"[0,NaN,"ab"]"#,
        ),
        (
            "union_negative_zero_canonicalized",
            "show(new Set([1]).union(like([-0, 0], 2)))",
            "[1,0]",
        ),
        (
            "union_objects_by_identity",
            "var o = {}, p = {}; var u = new Set([o]).union(like([p, o, p], 3)); u.size + ':' + (Array.from(u)[0] === o) + (Array.from(u)[1] === p)",
            "2:truetrue",
        ),
        (
            "intersection_overlapping_this_smaller",
            "show(new Set([5, 1, 3]).intersection(new Set([1, 2, 3, 4, 5, 6])))",
            "[5,1,3]",
        ),
        (
            "intersection_overlapping_other_smaller",
            "show(new Set([1, 2, 3, 4, 5, 6]).intersection(new Set([5, 1, 3])))",
            "[5,1,3]",
        ),
        (
            "intersection_disjoint",
            "show(new Set([1, 2]).intersection(new Set([3, 4])))",
            "[]",
        ),
        (
            "intersection_duplicate_yielding_keys",
            "show(new Set([1, 2, 3, 4]).intersection(like([3, 1, 3, 9, 1, 3], 2)))",
            "[3,1]",
        ),
        (
            "intersection_same_value_zero",
            "show(new Set([0, NaN, 'ab', 7]).intersection(like([-0, NaN, 0 / 0, 'a' + 'b', 'ab', -0], 2)))",
            r#"[0,NaN,"ab"]"#,
        ),
        (
            // `has` deletes and re-adds 1 and 2 once each, so the walk of THIS
            // meets them a second time at the tail.
            "intersection_has_readds_to_this",
            "var s = new Set([1, 2, 3]), seen = {}; var r = s.intersection({ size: 10, has: function (v) { if (v < 3 && !seen[v]) { seen[v] = true; s.delete(v); s.add(v); } return true; }, keys: function () { throw new Error('unused'); } }); show(r)",
            "[1,2,3]",
        ),
    ];
    for (name, source, expected) in cases {
        let (result, _) = run(&format!("{PRELUDE}{source}"));
        assert_eq!(result, expected, "{name}: {source}");
    }
}

/// The fastest of three runs of `source` with `N` bound to `n`, checking the
/// result each time.
fn fastest(source: &str, n: usize, expected: usize) -> f64 {
    (0..3)
        .map(|_| {
            let (result, seconds) = run(&format!("var N = {n};\n{source}"));
            assert_eq!(result, expected.to_string(), "N = {n}: {source}");
            seconds
        })
        .fold(f64::INFINITY, f64::min)
}

#[test]
fn union_and_intersection_build_their_result_in_linear_time() {
    // The two sets are built with `new Set(array)`, a linear path, so the
    // set method dominates the time when it is quadratic. Quadrupling `N`
    // multiplies a linear run by about four and a quadratic one by about
    // sixteen; the bound sits between, with room for a noisy host.
    let mk = "function mk(n, o) { var a = []; for (var i = 0; i < n; i++) a.push(i + o); return new Set(a); }\n";
    for (name, body, size) in [
        ("union", "mk(N, 0).union(mk(N, N)).size", 2),
        ("intersection", "mk(N, 0).intersection(mk(N, 0)).size", 1),
    ] {
        let source = format!("{mk}{body}");
        let small_n = 4000;
        let small = fastest(&source, small_n, size * small_n);
        let large = fastest(&source, 4 * small_n, size * 4 * small_n);
        let ratio = large / small;
        println!("SET_METHOD_SCALING {name} n={small_n} seconds={small:.6} n={} seconds={large:.6} ratio={ratio:.2}", 4 * small_n);
        assert!(
            ratio < 9.0,
            "{name}: 4x the keys took {ratio:.2}x the time ({small:.6}s -> {large:.6}s)"
        );
    }
}
