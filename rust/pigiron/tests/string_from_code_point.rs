//! Native Script witnesses for String.fromCodePoint and its inherited call paths.
#![cfg(feature = "conformance-cli")]

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, Store, StoreGroup},
    vm::{create_string_from_code_point_compartment, evaluate, DeliveryProgress, Evaluation},
};

const PROFILE: ScriptProfile = ScriptProfile::StringFromCodePoint55;
const BUDGET: u64 = 100_000_000;

fn install(group: &mut impl StoreGroup, sources: &[&str]) {
    for source in sources {
        let artifact = compile_artifact_for_profile(source, PROFILE)
            .unwrap_or_else(|error| panic!("{error:?}: {source}"));
        install_for_profile(group, 1, &artifact, PROFILE).unwrap();
    }
}

fn completed(group: &mut impl StoreGroup, source: &str, budget: u64) -> (u64, Value) {
    match evaluate(group, 1, source, budget).unwrap() {
        (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(value))) => {
            assert_eq!(fuel.schedule, PROFILE.schedule());
            (fuel.consumed, value)
        }
        result => panic!("{result:?} at {budget}: {source}"),
    }
}

fn check(source: &str, expected: Value) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_string_from_code_point_compartment(&mut group, 1, &[]).unwrap();
    install(&mut group, &[source]);
    assert_eq!(completed(&mut group, source, BUDGET).1, expected);
}

#[test]
fn preserves_exact_utf16_units_across_the_numeric_boundaries() {
    check(
        r#"
        const build = String.fromCodePoint;
        const poison = {valueOf() { throw 1; }};
        build.call(poison, -0, null, true, ' 0x10000 ', 0xd7ff, 0xd800, 65,
            0xdbff, 66, 0xdc00, 67, 0xdfff, 0xe000, 0xfffe, 0xffff, 0x10ffff);
        "#,
        Value::String(vec![
            0, 0, 1, 0xd800, 0xdc00, 0xd7ff, 0xd800, 65, 0xdbff, 66, 0xdc00, 67, 0xdfff, 0xe000,
            0xfffe, 0xffff, 0xdbff, 0xdfff,
        ]),
    );
}

#[test]
fn observes_coercion_order_errors_reentry_and_shared_locked_identity() {
    check(
        r#"
        const build = String.fromCodePoint;
        const marker = {};
        let trace = '';
        function fails(fn, expected) {
            try { fn(); } catch (error) {
                return error === expected || (typeof expected === 'function' && error instanceof expected);
            }
            return false;
        }
        function locked(owner, key, value) {
            const d = Object.getOwnPropertyDescriptor(owner, key);
            return d.value === value && !d.writable && !d.configurable && !d.enumerable;
        }
        const repeated = {
            get [Symbol.toPrimitive]() {
                if (this !== repeated) throw 1;
                trace += 'G';
                return this.convert;
            },
            convert(hint) {
                if (this !== repeated || hint !== 'number' || build(0x1f600) !== '\ud83d\ude00') throw 2;
                trace += 'A';
                this.convert = function (laterHint) {
                    if (this !== repeated || laterHint !== 'number') throw 3;
                    trace += 'B';
                    return 66;
                };
                return 65;
            },
        };
        if (build(repeated, repeated) !== 'AB' || trace !== 'GAGB') throw 4;
        const fallback = {
            get valueOf() {
                trace += 'V';
                return function () {
                    if (this !== fallback || arguments.length !== 0) throw 5;
                    return {};
                };
            },
            toString() {
                if (this !== fallback || arguments.length !== 0) throw 6;
                trace += 'S';
                return '67';
            },
        };
        const later = {get valueOf() { trace += '!'; throw marker; }};
        if (build(fallback) !== 'C' || trace !== 'GAGBVS') throw 7;
        if (!fails(() => build(NaN, later), RangeError) || trace !== 'GAGBVS') throw 8;
        if (!fails(() => build(65, later), marker) || trace !== 'GAGBVS!') throw 9;
        const invalid = [undefined, NaN, Infinity, -Infinity, -1, -0.25, 0.25, 0x110000, 0x100000041, 1e300];
        for (let i = 0; i < invalid.length; i++) {
            if (!fails(() => build(invalid[i]), RangeError)) throw 10;
        }
        const wrongType = [Symbol(), 1n, {valueOf() { return Symbol(); }},
            {valueOf() { return 1n; }}, {[Symbol.toPrimitive]: 1},
            {[Symbol.toPrimitive]() { return {}; }}];
        for (let i = 0; i < wrongType.length; i++) {
            if (!fails(() => build(wrongType[i]), TypeError)) throw 11;
        }
        const list = {
            get length() { trace += 'L'; return 2; },
            get 0() { trace += '0'; return later; },
            get 1() { trace += '1'; throw marker; },
        };
        if (!fails(() => Reflect.apply(build, null, list), marker) || trace !== 'GAGBVS!L01') throw 12;
        if (!fails(() => new build((trace += 'E', later)), TypeError) ||
            !fails(() => Reflect.construct(build, list), TypeError) || trace !== 'GAGBVS!L01E') throw 13;
        const branch = new Compartment();
        locked(String, 'fromCodePoint', build) && locked(build, 'length', 1) &&
            locked(build, 'name', 'fromCodePoint') && !Object.isExtensible(build) &&
            Object.getPrototypeOf(build) === Object.getPrototypeOf(Object) &&
            Reflect.ownKeys(build).join(',') === 'length,name' &&
            build === branch.globalThis.String.fromCodePoint &&
            build() === '' && build.apply(null, null) === '' &&
            fails(() => Reflect.apply(build, null, null), TypeError) &&
            build.bind(later, 65)(0x10000) === 'A\ud800\udc00' &&
            build.apply(later, [65]) === 'A' && build(new Number(66)) === 'B';
        "#,
        Value::Bool(true),
    );
}

#[test]
fn number_conversion_and_utf16_assembly_pay_one_credit_per_actual() {
    const SETUP: &str = "var method = Object.getPrototypeOf(Object);";
    const SELECT: &str = "method = String.fromCodePoint;";
    const CALLS: [(&str, &[u16], u64); 4] = [
        ("method();", &[], 0),
        ("method(65);", &[65], 1),
        ("method(0x10000);", &[0xd800, 0xdc00], 1),
        (
            "method(65, 0x10ffff, 0xd800);",
            &[65, 0xdbff, 0xdfff, 0xd800],
            3,
        ),
    ];
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_string_from_code_point_compartment(&mut group, 1, &[]).unwrap();
    install(&mut group, &[SETUP, SELECT]);
    completed(&mut group, SETUP, BUDGET);
    let controls = CALLS.map(|(source, _, _)| {
        install(&mut group, &[source]);
        let (work, value) = completed(&mut group, source, BUDGET);
        assert_eq!(value, Value::Undefined);
        work
    });
    completed(&mut group, SELECT, BUDGET);
    for ((source, expected, count), control) in CALLS.into_iter().zip(controls) {
        let exact = control + count;
        assert_eq!(
            completed(&mut group, source, exact),
            (exact, Value::String(expected.to_vec()))
        );
        // The native entry and two completion operations are the control's tail.
        let before_entry = control - 3;
        for budget in before_entry..exact {
            let (DeliveryProgress::FuelExhausted { fuel }, None) =
                evaluate(&mut group, 1, source, budget).unwrap()
            else {
                panic!("expected fuel stop at {budget}: {source}");
            };
            assert_eq!((fuel.consumed, fuel.remaining), (budget, 0));
        }
    }
}

#[test]
fn inherited_list_and_utf16_width_limits_have_separate_precedence() {
    const SETUP: &str = r#"
        var values = [];
        var marker = {};
        var trace = '';
        var pastBoundary = {valueOf() { trace += '!'; throw 99; }};
        var crossing = {valueOf() { trace += 'X'; return 0x10000; }};
        var invalid = {valueOf() { return -1; }};
        var abrupt = {get valueOf() { throw marker; }};
        var oversized = {length: 65537, get 0() { throw marker; }};
        for (let i = 0; i < 32768; i++) values[i] = 0x10000;
    "#;
    const EXACT: &str = "Reflect.apply(String.fromCodePoint, null, values).length === 65536;";
    const EXACT_BMP: &str =
        "String.fromCodePoint.apply(null, new Uint8Array(65536)).length === 65536;";
    const OVER: &str = "String.fromCodePoint.apply(null, values);";
    const CLEAN: &str = "trace === '';";
    const REFLECT_OVER: &str = "Reflect.apply(String.fromCodePoint, null, oversized);";
    const APPLY_OVER: &str = "String.fromCodePoint.apply(null, oversized);";
    const CROSS_PAIR: &str =
        "values[32767] = 65; values[32768] = crossing; values[32769] = pastBoundary;";
    const PRIMITIVE_PAIR: &str = "values[32768] = 0x10000;";
    const INVALID: &str = r#"
        values[32768] = invalid;
        (function () {
            try { Reflect.apply(String.fromCodePoint, null, values); }
            catch (error) { return error instanceof RangeError; }
            return false;
        })();
    "#;
    const ABRUPT: &str = r#"
        values[32768] = abrupt;
        (function () {
            try { Reflect.apply(String.fromCodePoint, null, values); }
            catch (error) { return error === marker; }
            return false;
        })();
    "#;
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_string_from_code_point_compartment(&mut group, 1, &[]).unwrap();
    install(
        &mut group,
        &[
            SETUP,
            EXACT,
            EXACT_BMP,
            OVER,
            CLEAN,
            REFLECT_OVER,
            APPLY_OVER,
            CROSS_PAIR,
            PRIMITIVE_PAIR,
            INVALID,
            ABRUPT,
        ],
    );
    completed(&mut group, SETUP, BUDGET);
    for source in [EXACT, EXACT_BMP] {
        assert_eq!(completed(&mut group, source, BUDGET).1, Value::Bool(true));
    }
    completed(&mut group, CROSS_PAIR, BUDGET);
    let resource_work = |group: &mut _, source, expected| {
        let (DeliveryProgress::ResourceExhausted { resource, fuel }, None) =
            evaluate(group, 1, source, BUDGET).unwrap()
        else {
            panic!("expected resource stop: {source}");
        };
        assert_eq!(resource, expected);
        fuel.consumed
    };
    resource_work(&mut group, REFLECT_OVER, "reflect-list-elements");
    resource_work(&mut group, APPLY_OVER, "array-length");
    let hook = resource_work(&mut group, OVER, "string-code-units");
    assert_eq!(completed(&mut group, CLEAN, BUDGET).1, Value::Bool(true));
    completed(&mut group, PRIMITIVE_PAIR, BUDGET);
    let primitive = resource_work(&mut group, OVER, "string-code-units");
    // List acquisition has the same work. The additional fuel witnesses the
    // current coercion even though its guest writes were rolled back.
    assert!(hook > primitive);
    assert_eq!(completed(&mut group, INVALID, BUDGET).1, Value::Bool(true));
    assert_eq!(completed(&mut group, ABRUPT, BUDGET).1, Value::Bool(true));
}
