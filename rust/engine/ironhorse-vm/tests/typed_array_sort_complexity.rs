//! `%TypedArray%.prototype.sort` does O(n log n) comparisons.
//!
//! It was an insertion sort, so the number of comparisons grew with the
//! square of the length. test262's
//! `staging/sm/TypedArray/sort_large_countingsort.js` sorts three 2^18-element
//! typed arrays and ran for minutes without a verdict, and
//! `staging/sm/TypedArray/sort_modifications.js` spent most of its time in
//! comparator calls. The comparator-call count is the deterministic witness:
//! an insertion sort of a reversed array calls it n(n-1)/2 times, a merge
//! sort at most n * ceil(log2 n).

use ironhorse_compile::compile_atoms;
use ironhorse_vm::{parse_symbols_checked, Interp};

fn run(source: &str) -> String {
    let (bytecode, symbols) = compile_atoms(source).unwrap();
    let mut vm = Interp::new();
    vm.link_intrinsics(&parse_symbols_checked(&symbols).unwrap());
    let out = vm.run(&bytecode);
    assert!(out.completed, "{source}: {:?}", out.halt);
    out.result
}

#[test]
fn a_comparator_sort_of_a_reversed_array_makes_n_log_n_calls() {
    // 4096 * 12 = 49152; an insertion sort makes 8386560 calls.
    let calls = run("(function(){
        var ta = new Int32Array(4096);
        for (var i = 0; i < ta.length; ++i) ta[i] = ta.length - i;
        var calls = 0;
        ta.sort(function (a, b) { calls++; return a - b; });
        for (var i = 0; i < ta.length; ++i) if (ta[i] !== i + 1) return 'unsorted at ' + i;
        return calls;
    })()");
    let calls: u64 = calls.parse().unwrap_or_else(|_| panic!("{calls}"));
    assert!(
        calls <= 4096 * 12,
        "{calls} comparator calls for 4096 elements"
    );
}

#[test]
fn the_default_sort_keeps_numeric_order_with_nan_last_and_negative_zero_first() {
    assert_eq!(
        run("(function(){
            var ta = new Float64Array([3, NaN, 0, -0, -Infinity, 1, NaN, Infinity, -2]);
            ta.sort();
            var out = [];
            for (var i = 0; i < ta.length; ++i) out.push(Object.is(ta[i], -0) ? '-0' : String(ta[i]));
            return out.join(',');
        })()"),
        "-Infinity,-2,-0,0,1,3,Infinity,NaN,NaN"
    );
    assert_eq!(
        run("(function(){
            var ta = new BigInt64Array([5n, -3n, 0n, 9007199254740993n, -9007199254740993n]);
            ta.sort();
            return Array.prototype.join.call(ta, ',');
        })()"),
        "-9007199254740993,-3,0,5,9007199254740993"
    );
}

#[test]
fn a_comparator_sort_is_stable() {
    // Sort by tens digit only: elements with an equal key keep their order.
    assert_eq!(
        run("(function(){
            var ta = new Uint8Array([31, 12, 35, 18, 11, 33, 14, 37, 10, 32]);
            ta.sort(function (a, b) { return Math.floor(a / 10) - Math.floor(b / 10); });
            return Array.prototype.join.call(ta, ',');
        })()"),
        "12,18,11,14,10,31,35,33,37,32"
    );
}

#[test]
fn a_comparator_exception_propagates_and_leaves_the_receiver_unwritten() {
    assert_eq!(
        run("(function(){
            var ta = new Int8Array([3, 2, 1, 0]);
            var calls = 0;
            try {
                ta.sort(function () { if (++calls === 2) throw new Error('stop'); return 1; });
            } catch (e) {
                return e.message + ':' + Array.prototype.join.call(ta, ',');
            }
            return 'no throw';
        })()"),
        "stop:3,2,1,0"
    );
}
