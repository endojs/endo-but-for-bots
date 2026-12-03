//! Public Script witnesses for the native UTF-16 reader.
#![cfg(feature = "conformance-cli")]

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, Store, StoreGroup},
    vm::{create_string_char_code_at_compartment, evaluate, DeliveryProgress, Evaluation},
};

const PROFILE: ScriptProfile = ScriptProfile::StringCharCodeAt48;
const BUDGET: u64 = 100_000_000;

fn install(group: &mut impl StoreGroup, source: &str) {
    let artifact = compile_artifact_for_profile(source, PROFILE)
        .unwrap_or_else(|error| panic!("compile: {error:?}\n{source}"));
    assert_eq!(
        &artifact.bytes()[..20],
        b"PIGIRON\0\x02\0\x30\0\x01\0\0\0\0\0\0\0"
    );
    install_for_profile(group, 1, &artifact, PROFILE).unwrap();
}

fn completed(group: &mut impl StoreGroup, source: &str, budget: u64) -> (u64, Value) {
    match evaluate(group, 1, source, budget).unwrap() {
        (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(value))) => {
            assert_eq!(fuel.schedule, "pigiron-script-work-48");
            (fuel.consumed, value)
        }
        other => panic!("evaluate at {budget}: {other:?}\n{source}"),
    }
}

fn check(source: &str) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_string_char_code_at_compartment(&mut group, 1, &[]).unwrap();
    install(&mut group, source);
    assert_eq!(completed(&mut group, source, BUDGET).1, Value::Bool(true));
}

#[test]
fn borrow_and_convert_with_the_required_receivers_and_hints() {
    check(
        r#"
        const method = String.prototype.charCodeAt;
        const sentinel = {};
        let trace = '';
        function typeError(fn) {
            try { fn(); } catch (e) { return e instanceof TypeError; }
            return false;
        }
        const bad = {get valueOf() { trace += '!'; throw sentinel; }};
        const nullish = typeError(() => method.call(null, bad))
            && typeError(() => method.apply(undefined, [bad]))
            && typeError(() => method());
        const boxed = new String('xy');
        Object.defineProperty(boxed, 'toString', {
            value: function () { return this === boxed ? 'AZ' : ''; }
        });
        const receiver = {};
        Object.defineProperty(receiver, Symbol.toPrimitive, {
            get() {
                trace += this === receiver ? 'G' : '?';
                return function (hint) {
                    trace += this === receiver && hint === 'string' && arguments.length === 1 ? 'S' : '?';
                    return '';
                };
            }
        });
        const position = {
            [Symbol.toPrimitive](hint) {
                trace += this === position && hint === 'number' && arguments.length === 1 ? 'N' : '?';
                return 0;
            }
        };
        nullish && trace === '' && 'AZ'.charCodeAt(0) === 65
            && method.call('AZ', 1) === 90 && method.apply(boxed, [1]) === 90
            && method.bind('AZ', 1)() === 90 && Reflect.apply(method, 'AZ', [1]) === 90
            && Number.isNaN(method.call(receiver, position, (trace += 'A', bad)))
            && trace === 'AGSN';
        "#,
    );
}

#[test]
fn reentry_captures_units_and_abrupt_conversion_stops_in_order() {
    check(
        r#"
        const method = String.prototype.charCodeAt;
        let trace = '';
        const sentinel = {};
        const position = {valueOf() { trace += '!'; return 0; }};
        const receiver = {
            toString() {
                trace += 'R';
                position.valueOf = function () {
                    trace += 'P';
                    const inner = method.call('Z', 0);
                    receiver.toString = function () { return 'XX'; };
                    return inner === 90 ? 1 : 0;
                };
                return 'AB';
            }
        };
        const captured = method.call(receiver, position);
        function throws(receiver, position, expected) {
            try { method.call(receiver, position); }
            catch (e) { return expected ? e === expected : e instanceof TypeError; }
            return false;
        }
        const throwing = {get [Symbol.toPrimitive]() { throw sentinel; }};
        const bad = {valueOf() { trace += '!'; return 0; }};
        const notCallable = {[Symbol.toPrimitive]: 1, valueOf: bad.valueOf};
        const objectResult = {[Symbol.toPrimitive]() { return {}; }, valueOf: bad.valueOf};
        const symbolResult = {[Symbol.toPrimitive]() { return Symbol.iterator; }};
        const bigintResult = {[Symbol.toPrimitive]() { return 0n; }};
        const ordinary = {
            [Symbol.toPrimitive]: null,
            toString() { trace += 'T'; return {}; },
            valueOf() { trace += 'V'; return 'XY'; }
        };
        const ordinaryIndex = {
            valueOf() { trace += 'v'; return {}; },
            toString() { trace += 't'; return '1'; }
        };
        captured === 66 && trace === 'RP'
            && throws(throwing, bad, sentinel)
            && throws('', throwing, sentinel)
            && throws('', {get valueOf() { throw sentinel; }}, sentinel)
            && throws(notCallable, bad) && throws('A', notCallable)
            && throws(objectResult, bad) && throws('A', objectResult)
            && throws(Symbol.iterator, bad) && throws(symbolResult, bad)
            && throws('A', Symbol.iterator) && throws('A', symbolResult)
            && throws('A', 0n) && throws('A', bigintResult)
            && method.call(-12345678901234567890n, 20) === 48
            && method.call(true, 1) === 114 && method.call(12, 1) === 50
            && method.call(ordinary, ordinaryIndex) === 89 && trace === 'RPTVvt';
        "#,
    );
}

const UNITS: &str = r#"'\0\uD83D\uDE00\uD800A\uDC00\uFFFF'"#;

#[test]
fn exact_successful_number_bits_and_guest_nan_predicate() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_string_char_code_at_compartment(&mut group, 1, &[]).unwrap();
    for (position, expected) in [
        ("", 0_u16),
        ("undefined", 0),
        ("NaN", 0),
        ("-0", 0),
        ("-0.99", 0),
        ("0", 0),
        ("1", 0xd83d),
        ("1.99", 0xd83d),
        ("2", 0xde00),
        ("3", 0xd800),
        ("4", 65),
        ("5", 0xdc00),
        ("6", 0xffff),
    ] {
        let source = format!("{UNITS}.charCodeAt({position});");
        install(&mut group, &source);
        let Value::Number(number) = completed(&mut group, &source, BUDGET).1 else {
            panic!("expected Number at {position:?}");
        };
        assert_eq!(
            number.to_bits(),
            f64::from(expected).to_bits(),
            "{position:?}"
        );
    }
    let source = format!(
        "(function () {{ for (const i of [-1, -1.99, 7, 1e300, -1e300, Infinity, -Infinity]) if (!Number.isNaN({UNITS}.charCodeAt(i))) return false; return true; }})();"
    );
    install(&mut group, &source);
    assert_eq!(completed(&mut group, &source, BUDGET).1, Value::Bool(true));
}

// Interpret the exact binary64 rational without host float truncation or casts.
fn expected_index(bits: u64, width: u64) -> Option<usize> {
    let exponent = ((bits >> 52) & 0x7ff) as i32;
    let fraction = bits & ((1 << 52) - 1);
    if exponent == 0x7ff {
        return (fraction != 0).then_some(0);
    }
    let significand = fraction + if exponent == 0 { 0 } else { 1 << 52 };
    let denominator_power = 1075 - exponent.max(1);
    let magnitude = match denominator_power {
        ..=-1 => return None, // At least 2**53, beyond this fixture.
        0..=52 => significand / (1 << denominator_power),
        _ => 0,
    };
    (magnitude < width && (bits >> 63 == 0 || magnitude == 0)).then_some(magnitude as usize)
}

#[test]
fn both_binary64_signs_and_all_exponents_match_the_rational_oracle() {
    let units = [0_u16, 0xd83d, 0xde00, 0xd800, 65, 0xdc00, 0xffff];
    let mut cases = Vec::new();
    for sign in 0..=1_u64 {
        for exponent in 0..=2047_u64 {
            for fraction in [
                0,
                1,
                (1 << 51) - 1,
                1 << 51,
                (1 << 51) + 1,
                (1 << 52) - 2,
                (1 << 52) - 1,
            ] {
                cases.push((sign << 63) | (exponent << 52) | fraction);
            }
        }
    }
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_string_char_code_at_compartment(&mut group, 1, &[]).unwrap();
    for (batch, slice) in cases.chunks(128).enumerate() {
        let inputs: Vec<_> = slice
            .iter()
            .map(|bits| {
                let number = f64::from_bits(*bits);
                if number.is_nan() {
                    "NaN".into()
                } else if number == f64::INFINITY {
                    "Infinity".into()
                } else if number == f64::NEG_INFINITY {
                    "-Infinity".into()
                } else {
                    format!("{number:e}")
                }
            })
            .collect();
        let outputs: Vec<_> = slice
            .iter()
            .map(|bits| {
                expected_index(*bits, units.len() as u64)
                    .map_or("-1".into(), |i| units[i].to_string())
            })
            .collect();
        let source = format!(
            r#"
            {{
                const input = [{}], output = [{}];
                for (let i = 0; i < input.length; i++) {{
                    const value = {UNITS}.charCodeAt(input[i]);
                    if (output[i] === -1 ? !Number.isNaN(value) : value !== output[i] || (value === 0 && 1 / value !== Infinity))
                        throw i;
                }}
                true;
            }}
        "#,
            inputs.join(","),
            outputs.join(",")
        );
        install(&mut group, &source);
        assert_eq!(
            completed(&mut group, &source, BUDGET).1,
            Value::Bool(true),
            "batch {batch}"
        );
    }
}

fn fuel_stop(group: &mut impl StoreGroup, source: &str, budget: u64, consumed: u64) {
    let (DeliveryProgress::FuelExhausted { fuel }, None) =
        evaluate(group, 1, source, budget).unwrap()
    else {
        panic!("expected Fuel at {budget}: {source}")
    };
    assert_eq!(fuel.schedule, "pigiron-script-work-48");
    assert_eq!(
        (fuel.initial, fuel.consumed, fuel.remaining),
        (budget, consumed, budget - consumed)
    );
}

#[test]
fn advertised_leaf_debits_are_atomic_for_all_copy_widths() {
    let store = MemoryStore::new();
    for width in [0_u64, 1, 64, 65, 65_536] {
        let mut group = store.begin(None).unwrap();
        create_string_char_code_at_compartment(&mut group, 1, &[]).unwrap();
        let text = if width == 65_536 {
            "let text = 'X'; for (let i = 0; i < 16; i++) text += text;".into()
        } else {
            format!("let text = '{}';", "X".repeat(width as usize))
        };
        // Function.prototype is an ordinary callable taking precisely native entry work.
        let setup = format!("{text} let method = Object.getPrototypeOf(Object);");
        let select = "method = String.prototype.charCodeAt;";
        let sources = ["method.call(text);", "method.call(text, 0);"];
        for source in [&setup, select].into_iter().chain(sources) {
            install(&mut group, source);
        }
        completed(&mut group, &setup, BUDGET);
        let controls = sources.map(|s| {
            let (work, value) = completed(&mut group, s, BUDGET);
            assert_eq!(value, Value::Undefined);
            work
        });
        completed(&mut group, select, BUDGET);
        for (source, control) in sources.into_iter().zip(controls) {
            // Native entry and the two result completion opcodes form the control's tail.
            let mut spent = control - 3;
            for debit in [1, 1, width.div_ceil(64), 1]
                .into_iter()
                .filter(|n| *n != 0)
            {
                fuel_stop(&mut group, source, spent + debit - 1, spent);
                spent += debit;
            }
            fuel_stop(&mut group, source, spent, spent);
            fuel_stop(&mut group, source, spent + 1, spent + 1);
            let exact = spent + 2;
            for budget in [exact, BUDGET] {
                let (work, value) = completed(&mut group, source, budget);
                assert_eq!(work, exact);
                let Value::Number(number) = value else {
                    panic!("expected Number")
                };
                if width == 0 {
                    assert!(number.is_nan());
                } else {
                    assert_eq!(number.to_bits(), 88_f64.to_bits());
                }
            }
        }
        group.discard().unwrap();
    }
}

#[test]
fn metered_throw_rolls_back_and_replay_propagates_the_original_value() {
    const PREPARE: &str = r#"
        var trace = '';
        const sentinel = {};
        const receiver = {toString() { trace += 'R'; return ''; }};
        const position = {get valueOf() { trace += 'P'; throw sentinel; }};
        const later = {valueOf() { trace += '!'; return 0; }};
    "#;
    const RUN: &str = r#"
        (function () {
            try { String.prototype.charCodeAt.call(receiver, position, later); }
            catch (e) { return e === sentinel && trace === 'RP'; }
            return false;
        })();
    "#;
    const CLEAN: &str = "trace === '';";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_string_char_code_at_compartment(&mut group, 1, &[]).unwrap();
    for source in [PREPARE, RUN, CLEAN] {
        install(&mut group, source);
    }
    completed(&mut group, PREPARE, BUDGET);
    // Exact native and hook cutoffs are independently exercised by the
    // primitive witness. Sweep this full delivery to cross every debit of
    // the recording receiver and the throwing getter.
    let reset = "trace = '';";
    install(&mut group, reset);
    let (exact, result) = completed(&mut group, RUN, BUDGET);
    assert_eq!(result, Value::Bool(true));
    completed(&mut group, reset, BUDGET);
    for budget in 0..exact {
        let (DeliveryProgress::FuelExhausted { fuel }, None) =
            evaluate(&mut group, 1, RUN, budget).unwrap()
        else {
            panic!("expected Fuel at {budget}, complete at {exact}");
        };
        assert_eq!(fuel.initial, budget);
        assert_eq!(fuel.consumed + fuel.remaining, budget);
        assert_eq!(completed(&mut group, CLEAN, BUDGET).1, Value::Bool(true));
    }
    assert_eq!(
        completed(&mut group, RUN, exact),
        (exact, Value::Bool(true))
    );
}

#[test]
fn reflect_handoff_keeps_the_exact_argument_ceiling() {
    const SETUP: &str = r#"
        const dense = [];
        for (let i = 0; i < 65536; i++) dense[i] = 0;
        dense[65535] = {valueOf() { throw 'later conversion'; }};
        const sparse = [];
        sparse.length = 65537;
        Object.defineProperty(sparse, '0', {get() { throw 'indexed Get'; }});
    "#;
    const MAX: &str = "Reflect.apply(String.prototype.charCodeAt, 'A', dense);";
    const ABOVE_MAX: &str = "Reflect.apply(String.prototype.charCodeAt, 'A', sparse);";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_string_char_code_at_compartment(&mut group, 1, &[]).unwrap();
    for source in [SETUP, MAX, ABOVE_MAX] {
        install(&mut group, source);
    }
    completed(&mut group, SETUP, BUDGET);
    assert_eq!(completed(&mut group, MAX, BUDGET).1, Value::Number(65.0));
    assert!(matches!(
        evaluate(&mut group, 1, ABOVE_MAX, BUDGET).unwrap(),
        (
            DeliveryProgress::ResourceExhausted {
                resource: "reflect-list-elements",
                ..
            },
            None
        )
    ));
}

#[test]
fn bigint_receiver_reuses_the_owned_decimal_materialization() {
    const SETUP: &str = r#"
        const input = -1234567890123456789012345678901234567890n;
        let method = String.prototype.slice;
    "#;
    const SELECT: &str = "method = String.prototype.charCodeAt;";
    const CALL: &str = "method.call(input, 0);";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_string_char_code_at_compartment(&mut group, 1, &[]).unwrap();
    for source in [SETUP, SELECT, CALL] {
        install(&mut group, source);
    }
    completed(&mut group, SETUP, BUDGET);
    let (slice, result) = completed(&mut group, CALL, BUDGET);
    assert_eq!(
        result,
        Value::String(
            "-1234567890123456789012345678901234567890"
                .encode_utf16()
                .collect()
        )
    );
    completed(&mut group, SELECT, BUDGET);
    // Both paths use the same caller, inherited decimal helper, and Number
    // conversion. Slice alone pays one credit for its 41-unit result copy.
    assert_eq!(
        completed(&mut group, CALL, slice - 1),
        (slice - 1, Value::Number(45.0))
    );
}

#[test]
fn max_width_still_compares_before_narrowing() {
    check(
        r#"
        let text = 'X';
        for (let i = 0; i < 15; i++) text += text;
        text += text.slice(1) + '\uFFFF';
        text.length === 65536 && text.charCodeAt(65535.99) === 65535 &&
            Number.isNaN(text.charCodeAt(65536)) &&
            Number.isNaN(text.charCodeAt(4294967296)) &&
            Number.isNaN(text.charCodeAt(2**53));
        "#,
    );
}

#[test]
fn oversized_decimal_receiver_stops_before_position_lookup() {
    // 16**55000 needs more than 65,536 decimal code units, while the
    // hexadecimal source and the BigInt payload still fit their ceilings.
    let prepare = format!(
        "const huge = 0x1{}n; let method = String.prototype.slice; {}",
        "0".repeat(55_000),
        "const receiver = {toString() { return huge; }};
         const position = {get valueOf() { throw 'position reached'; }};"
    );
    const SELECT: &str = "method = String.prototype.charCodeAt;";
    const CALL: &str = "method.call(receiver, position);";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_string_char_code_at_compartment(&mut group, 1, &[]).unwrap();
    for source in [&prepare, SELECT, CALL] {
        install(&mut group, source);
    }
    completed(&mut group, &prepare, BUDGET);
    let stop = |group: &mut _| {
        let (
            DeliveryProgress::ResourceExhausted {
                resource: "string-code-units",
                fuel,
            },
            None,
        ) = evaluate(group, 1, CALL, BUDGET).unwrap()
        else {
            panic!("expected the inherited decimal String-width stop");
        };
        fuel.consumed
    };
    let expected = stop(&mut group);
    completed(&mut group, SELECT, BUDGET);
    assert_eq!(stop(&mut group), expected);
}
