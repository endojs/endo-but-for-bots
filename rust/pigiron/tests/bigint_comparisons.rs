//! Strict guest comparison through the normal compiler, realm and delivery entry points.
#![forbid(unsafe_code)]
#![cfg(feature = "conformance-cli")]

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, Store},
    vm::{create_bigint_comparisons_compartment, evaluate, DeliveryProgress, Evaluation},
};

fn runs_true(source: &str) {
    let profile = ScriptProfile::BigIntComparisons58;
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_bigint_comparisons_compartment(&mut group, 1, &[]).unwrap();
    let artifact = compile_artifact_for_profile(source, profile).unwrap();
    install_for_profile(&mut group, 1, &artifact, profile).unwrap();
    let result = evaluate(&mut group, 1, source, 50_000_000).unwrap();
    assert!(
        matches!(result, (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(Value::Bool(true)))) if fuel.schedule == profile.schedule()),
        "{result:?}"
    );
}

#[test]
fn all_relations_evaluate_operands_and_coerce_in_source_order() {
    // GetValue on both expressions precedes the first ToPrimitive.
    runs_true(
        r#"
        let seen = '';
        const left = { [Symbol.toPrimitive](hint) { seen += 'L' + hint; return -1n; } };
        const right = { [Symbol.toPrimitive](hint) { seen += 'R' + hint; return '-2'; } };
        const pair = { get a() { seen += 'a'; return left; }, get b() { seen += 'b'; return right; } };
        function check(result, expected) {
            if (result !== expected || seen !== 'abLnumberRnumber') throw seen;
            seen = '';
        }
        check(pair.a < pair.b, false);
        check(pair.a <= pair.b, false);
        check(pair.a > pair.b, true);
        check(pair.a >= pair.b, true);
        const marker = {};
        const bad = { [Symbol.toPrimitive]() { seen += 'X'; throw marker; } };
        const sym = { [Symbol.toPrimitive]() { seen += 'S'; return Symbol(); } };
        try { bad <= right; throw 1; } catch (e) { if (e !== marker || seen !== 'X') throw 2; }
        seen = '';
        try { sym > bad; throw 3; } catch (e) { if (e !== marker || seen !== 'SX') throw 4; }
        true;
    "#,
    );
}

#[test]
fn unordered_values_and_signed_fractions_use_exact_mathematical_order() {
    runs_true(
        r#"
        const n = 9007199254740993n;
        const w = Object(n);
        const nan = 0 / 0;
        function unordered(a, b) {
            return !(a == b || a < b || a <= b || a > b || a >= b) && a != b;
        }
        let thrown = false;
        try { w <= Symbol(); } catch(e) { thrown = e instanceof TypeError; }
        thrown && unordered(w, nan) && unordered(nan, w) &&
            unordered(w, undefined) && unordered(' 1e3 ', w) &&
            unordered(w, '\ud800') && unordered('+0x01', 1n) &&
            0n == '' && 0n == false && 1n == true && 0n != null && 0n >= null &&
            n > 9007199254740992 && w == '9007199254740993' && w != 9007199254740992 &&
            n < 9007199254740994 && -17n > -17.25 && -17.25 <= -17n &&
            0n < 5e-324 && 0n > -5e-324 && 0n == -0 &&
            Object(-44n) < Object(-1n) && -1n <= -1n && 0n > -Infinity && n < Infinity;
    "#,
    );
}

#[test]
fn loose_equality_calls_only_the_selected_hook_and_keeps_collection_keys_distinct() {
    runs_true(
        r#"
        let seen = '';
        const wrap = Object(31n);
        const other = Object(31n);
        const hook = {
            [Symbol.toPrimitive](hint) { seen += hint; return ' 0x1f '; }
        };
        if (hook == other || hook == null || hook == undefined || seen !== '') throw 1;
        if (31n != hook || seen !== 'default') throw 2;
        seen = '';
        if (hook != 31n || seen !== 'default') throw 3;
        const keys = new Map();
        keys.set(31n, 'integer');
        keys.set(31, 'number');
        keys.set(wrap, 'wrapper');
        31n !== 31 && wrap !== other && wrap != other && 31n == wrap &&
            keys.size === 3 && keys.get(31n) === 'integer' &&
            keys.get(31) === 'number' && keys.get(wrap) === 'wrapper';
    "#,
    );
}

#[test]
fn adjacent_integers_straddle_both_finite_binary64_extremes() {
    // f64::MAX is 53 one bits followed by 971 zero bits. Build the guest
    // integer literal independently of Number-to-BigInt conversion.
    let exact = format!("0x{}8{}n", "f".repeat(13), "0".repeat(242));
    let script = r#"
        const integer = MAX_FINITE_INTEGER;
        const number = 1.7976931348623157e308;
        function check(a, b, order) {
            if ((a < b) !== (order < 0) || (a <= b) !== (order <= 0) ||
                (a > b) !== (order > 0) || (a >= b) !== (order >= 0) ||
                (a == b) !== (order === 0) || (a != b) !== (order !== 0)) throw order;
        }
        function both(a, b, order) { check(a, b, order); check(b, a, -order); }
        both(integer, number, 0);
        both(integer - 1n, number, -1);
        both(integer + 1n, number, 1);
        both(-integer, -number, 0);
        both(-integer - 1n, -number, -1);
        both(-integer + 1n, -number, 1);
        both(-integer, -Infinity, 1);
        both(integer, Infinity, -1);
        true;
    "#;
    runs_true(&script.replace("MAX_FINITE_INTEGER", &exact));
}
