#![cfg(feature = "conformance-cli")]

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, Store, StoreGroup},
    vm::{create_string_code_units_compartment, evaluate, DeliveryProgress, Evaluation},
};

const PROFILE: ScriptProfile = ScriptProfile::StringCodeUnits45;
const BUDGET: u64 = 100_000_000;

fn install(group: &mut impl StoreGroup, source: &str) {
    let artifact = compile_artifact_for_profile(source, PROFILE)
        .unwrap_or_else(|error| panic!("compile {source}: {error:?}"));
    install_for_profile(group, 1, &artifact, PROFILE).unwrap();
}

fn completed(group: &mut impl StoreGroup, source: &str, budget: u64) -> (u64, Value) {
    match evaluate(group, 1, source, budget).unwrap() {
        (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(value))) => {
            (fuel.consumed, value)
        }
        other => panic!("evaluate {source}: {other:?}"),
    }
}

fn check(source: &str) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_string_code_units_compartment(&mut group, 1, &[]).unwrap();
    install(&mut group, source);
    assert_eq!(completed(&mut group, source, BUDGET).1, Value::Bool(true));
}

#[test]
fn slice_receiver_and_endpoint_conversion() {
    // SCN-01 through SCN-04.
    check(
        r#"
        const slice = String.prototype.slice;
        function typeError(fn) {
            try { fn(); } catch (e) { return e instanceof TypeError; }
            return false;
        }
        let trace = '';
        const start = {};
        Object.defineProperty(start, 'valueOf', {
            get: function () { trace += '!'; throw start; }
        });
        const invalid = typeError(function () { slice.call(null, start); })
            && typeError(function () { slice.call(undefined, start); })
            && typeError(function () { slice.call(Symbol.iterator, start); });
        const receiver = {};
        Object.defineProperty(receiver, Symbol.toPrimitive, {
            get: function () {
                trace += this === receiver ? 'G' : '?';
                return function (hint) {
                    trace += this === receiver && hint === 'string' ? 'C' : '?';
                    return null;
                };
            }
        });
        const boxed = new String('boxed');
        Object.defineProperty(boxed, 'toString', {
            value: function () { return this === boxed ? 'override' : '?'; }
        });
        const exotic = {};
        exotic[Symbol.toPrimitive] = function () { return Symbol.iterator; };
        const text = 'abcd';
        const units = 'A\uD83D\uDE00\uD800B\uDC00';
        invalid && trace === '' && slice.call(12345, 1, 4) === '234'
            && Reflect.apply(slice, receiver, []) === 'null' && trace === 'GC'
            && slice.apply(boxed, []) === 'override'
            && typeError(function () { slice.call(exotic); })
            && text.slice() === text && text.slice(undefined, undefined) === text
            && text.slice(0, {valueOf: function () { return undefined; }}) === ''
            && text.slice(0, null) === '' && text.slice(-2.9, Infinity) === 'cd'
            && text.slice(-Infinity, -1) === 'abc'
            && text.slice(Infinity, -Infinity) === '' && text.slice(NaN, -0.9) === ''
            && text.slice(-0, 1) === 'a' && text.slice(1e300, 1e300) === ''
            && text.slice(-1e300, 1e300) === text
            && units.slice(1, 2) === '\uD83D' && units.slice(2, 3) === '\uDE00'
            && units.slice(1, 3) === '\uD83D\uDE00'
            && units.slice(3, 4) === '\uD800' && units.slice(-1) === '\uDC00';
        "#,
    );
}

#[test]
fn slice_reentry_retains_source_and_converts_end() {
    // SCN-05.
    check(
        r#"
        const slice = String.prototype.slice;
        const sentinel = {};
        let trace = '';
        let inner;
        let index = 1;
        let throws = false;
        const receiver = {};
        function original() { trace += 'R'; return 'abc'; }
        receiver[Symbol.toPrimitive] = original;
        const end = { valueOf: function () { trace += '?'; return 0; } };
        const start = {
            valueOf: function () {
                trace += 'S';
                receiver[Symbol.toPrimitive] = function () { return 'wrong'; };
                end.valueOf = function () {
                    trace += 'E';
                    if (throws) throw sentinel;
                    return 3;
                };
                inner = 'xy'.slice(1);
                return index;
            }
        };
        const third = { valueOf: function () { trace += '!'; } };
        const first = slice.call(receiver, start, end, (trace += 'A', third));
        receiver[Symbol.toPrimitive] = original;
        index = 99;
        const empty = slice.call(receiver, start, end, third);
        receiver[Symbol.toPrimitive] = original;
        throws = true;
        let caught = false;
        try { slice.call(receiver, start, end, third); }
        catch (e) { caught = e === sentinel; }
        try { ''.slice(0, end); }
        catch (e) { caught = caught && e === sentinel; }
        first === 'bc' && inner === 'y' && empty === '' && caught
            && trace === 'ARSERSERSEE';
        "#,
    );
}

#[test]
fn from_char_code_preserves_units_and_ignores_receiver() {
    // SCN-06. Exercise extracted, bound and borrowed calls.
    check(
        r#"
        const from = String.fromCharCode;
        const bound = from.bind(null, 0xDC00);
        const all = from.call(null, 0xD83D, 0xDE00, 0xD800, 0xDC00, 0x10041,
            -1.9, 65536, -65537, -0, NaN, Infinity, -Infinity, 4503599627370497, 2**67);
        typeof all === 'string' && from.call(null) === '' && from.call(null, undefined) === '\0'
            && all === '\uD83D\uDE00\uD800\uDC00A\uFFFF\0\uFFFF\0\0\0\0\u0001\0'
            && from(0xD83D) === '\uD83D' && from(0xDE00) === '\uDE00'
            && from(0xD800) === '\uD800' && bound() === '\uDC00';
        "#,
    );
}

#[test]
fn from_char_code_reentry_and_abrupt_coercion() {
    // SCN-07 and SCN-08.
    check(
        r#"
        const from = String.fromCharCode;
        const sentinel = {};
        let trace = '';
        let inner;
        const b = { valueOf: function () { trace += '?'; return 0; } };
        const c = { valueOf: function () { trace += 'C'; return 3; } };
        function changeB() {
            b.valueOf = function () {
                trace += this === b && arguments.length === 0 ? 'B' : '?';
                inner = from(0xD800);
                throw sentinel;
            };
        }
        const a = {
            valueOf: function () {
                trace += this === a && arguments.length === 0 ? 'A' : '?';
                changeB();
                return NaN;
            },
            toString: function () {
                trace += this === a && arguments.length === 0 ? 'S' : '?';
                return '65';
            }
        };
        function fails(value, expected) {
            try { from(value, c); }
            catch (e) { return expected === sentinel ? e === expected : e instanceof TypeError; }
            return false;
        }
        let abrupt = false;
        try { from(a, b, c); } catch (e) { abrupt = e === sentinel; }
        a.valueOf = function () { trace += this === a ? 'V' : '?'; changeB(); return {}; };
        let fallback = false;
        try { from(a, b, c); } catch (e) { fallback = e === sentinel; }
        const exoticGetter = {};
        Object.defineProperty(exoticGetter, Symbol.toPrimitive, {
            get: function () { throw sentinel; }
        });
        const ordinaryGetter = {};
        Object.defineProperty(ordinaryGetter, 'valueOf', {
            get: function () { throw sentinel; }
        });
        const rejected = { valueOf: function () { trace += '!'; return 0; } };
        const noncallable = { valueOf: rejected.valueOf };
        const objectResult = { valueOf: rejected.valueOf };
        const symbolResult = { valueOf: rejected.valueOf };
        noncallable[Symbol.toPrimitive] = 1;
        objectResult[Symbol.toPrimitive] = function () { return {}; };
        symbolResult[Symbol.toPrimitive] = function () { return Symbol.iterator; };
        const nullHook = { valueOf: 1, toString: function () { return '66'; } };
        nullHook[Symbol.toPrimitive] = null;
        abrupt && fallback && inner === '\uD800'
            && fails(exoticGetter, sentinel) && fails(ordinaryGetter, sentinel)
            && fails(noncallable) && fails(objectResult) && fails(symbolResult)
            && fails(Symbol.iterator)
            && fails({valueOf: function () { return {}; }, toString: function () { return {}; }})
            && from(nullHook) === 'B' && trace === 'ABVSB';
        "#,
    );
}

#[test]
fn coercion_is_looked_up_again_for_repeated_arguments() {
    // SCN-13.
    check(
        r#"
        const slice = String.prototype.slice;
        const from = String.fromCharCode;
        let trace = '';
        const value = {};
        function second(hint) {
            trace += this === value && hint === 'number' && arguments.length === 1 ? 'B' : '?';
            return 66;
        }
        Object.defineProperty(value, Symbol.toPrimitive, {
            configurable: true,
            get: function () {
                trace += this === value ? 'G' : '?';
                Object.defineProperty(value, Symbol.toPrimitive, {value: second.bind(this)});
                return function (hint) {
                    trace += this === value && hint === 'number' && arguments.length === 1 ? 'A' : '?';
                    return 65;
                };
            }
        });
        const receiver = {};
        receiver[Symbol.toPrimitive] = function () { return undefined; };
        const undefinedText = slice.call(receiver);
        receiver[Symbol.toPrimitive] = function () { return null; };
        const ordinary = {
            toString: function () {
                trace += this === ordinary && arguments.length === 0 ? 'S' : '?';
                return 'ordinary';
            }
        };
        from(value, value) === 'AB' && slice.call(ordinary) === 'ordinary'
            && undefinedText === 'undefined' && slice.call(receiver) === 'null' && trace === 'GABS';
        "#,
    );
}

fn fuel_stop(group: &mut impl StoreGroup, source: &str, budget: u64, consumed: u64) {
    let (DeliveryProgress::FuelExhausted { fuel }, None) =
        evaluate(group, 1, source, budget).unwrap()
    else {
        panic!("expected Fuel in {source} at {budget}");
    };
    assert_eq!(fuel.initial, budget);
    assert_eq!(fuel.consumed, consumed, "{source} at budget {budget}");
    assert_eq!(fuel.remaining, budget - consumed);
}

fn meter_leaf(setup: &str, source: &str, choose_method: &str, debits: &[u64], expected: Value) {
    // The Function constructor has no global binding in this profile.
    // Retrieve the Object constructor's internal prototype, Function.prototype.
    // It is a one-credit native no-op that accepts the same receiver and arguments.
    let setup = format!("{setup}\nlet method = Object.getPrototypeOf(Object);");
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_string_code_units_compartment(&mut group, 1, &[]).unwrap();
    for program in [&setup, source, choose_method] {
        install(&mut group, program);
    }
    completed(&mut group, &setup, BUDGET);
    let (control, value) = completed(&mut group, source, BUDGET);
    assert_eq!(value, Value::Undefined);
    completed(&mut group, choose_method, BUDGET);

    // The caller ends with SetCompletion and ReturnScript at one credit each.
    let mut used = control - 3; // Remove the control's native entry and caller tail.
    for debit in debits.iter().copied().filter(|cost| *cost != 0) {
        fuel_stop(&mut group, source, used, used);
        if debit > 1 {
            fuel_stop(&mut group, source, used + debit - 1, used);
        }
        used += debit;
    }
    fuel_stop(&mut group, source, used, used);
    fuel_stop(&mut group, source, used + 1, used + 1);
    let exact = used + 2;
    assert_eq!(
        completed(&mut group, source, exact),
        (exact, expected.clone())
    );
    assert_eq!(completed(&mut group, source, BUDGET), (exact, expected));
}

#[test]
fn slice_leaf_fuel_brackets_each_debit() {
    // SCN-09. Measure the receiver copy and result copy separately even at
    // widths where they debit more than one credit.
    for width in [0_u64, 1, 64, 65, 65_536] {
        let text = if width == 65_536 {
            "let text = 'x'; for (let i = 0; i < 16; i++) text += text;".into()
        } else {
            format!("let text = '{}';", "x".repeat(width as usize))
        };
        let units = width.div_ceil(64);
        let expected = Value::String(vec![u16::from(b'x'); width as usize]);
        for (source, debits) in [
            ("method.call(text);", vec![1, 1, units, 1, units]),
            (
                "method.call(text, 0, undefined);",
                vec![1, 1, units, 1, units],
            ),
            (
                "method.call(text, 0, 65536);",
                vec![1, 1, units, 1, 1, units],
            ),
        ] {
            meter_leaf(
                &text,
                source,
                "method = String.prototype.slice;",
                &debits,
                expected.clone(),
            );
        }
        meter_leaf(
            &text,
            "method.call(text, 65536, undefined);",
            "method = String.prototype.slice;",
            &[1, 1, units, 1],
            Value::String(vec![]),
        );
    }
}

#[test]
fn from_char_code_leaf_fuel_brackets_each_debit() {
    // SCN-09. Missing and explicit undefined have distinct schedules.
    for args in [vec![], vec!["65"], vec!["65"; 65], vec!["undefined"]] {
        let unit = if args == ["undefined"] { 0 } else { 65 };
        meter_leaf(
            "",
            &format!("method({});", args.join(",")),
            "method = String.fromCharCode;",
            &vec![1; args.len() + 1],
            Value::String(vec![unit; args.len()]),
        );
    }
    let text = format!("{}65", " ".repeat(63));
    meter_leaf(
        &format!("let text = '{text}';"),
        "method(text);",
        "method = String.fromCharCode;",
        &[1, 1, 2],
        Value::String(vec![65]),
    );
}

#[test]
fn reflect_apply_validates_argument_ceiling_before_gets() {
    // SCN-12. A getter on the sparse array would throw instead of yielding
    // the inherited Resource stop if an indexed Get were allowed.
    const SETUP: &str = r#"
        const dense = [];
        for (let i = 0; i < 65536; i++) dense[i] = 65;
        dense[0] = 0xD800;
        dense[65535] = 0xDC00;
        const sparse = [];
        sparse.length = 65537;
        Object.defineProperty(sparse, '0', {get: function () { throw 'indexed Get'; }});
    "#;
    const AT_LIMIT: &str = "Reflect.apply(String.fromCharCode, null, dense);";
    const ABOVE_LIMIT: &str = "Reflect.apply(String.fromCharCode, null, sparse);";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_string_code_units_compartment(&mut group, 1, &[]).unwrap();
    for source in [SETUP, AT_LIMIT, ABOVE_LIMIT] {
        install(&mut group, source);
    }
    completed(&mut group, SETUP, BUDGET);
    let mut expected = vec![65; 65_536];
    expected[0] = 0xd800;
    expected[65_535] = 0xdc00;
    assert_eq!(
        completed(&mut group, AT_LIMIT, BUDGET).1,
        Value::String(expected)
    );
    assert!(matches!(
        evaluate(&mut group, 1, ABOVE_LIMIT, BUDGET).unwrap(),
        (
            DeliveryProgress::ResourceExhausted {
                resource: "reflect-list-elements",
                ..
            },
            None
        )
    ));
}

// Rational interpretation of the encoding, independent of production
// floating-point truncation and remainder. For powers large enough to exceed
// either requested output range, bound the magnitude and compute the residue
// separately. The shifts never truncate any bits relevant to either result.
fn exact_binary64(bits: u64) -> (usize, u16) {
    let exponent = ((bits >> 52) & 0x7ff) as i32;
    let negative = (bits >> 63) != 0;
    let fraction = bits & ((1 << 52) - 1);
    if exponent == 0x7ff {
        let endpoint = if fraction == 0 && !negative { 4 } else { 0 };
        return (endpoint, 0);
    }

    let significand = if exponent == 0 {
        fraction
    } else {
        (1 << 52) + fraction
    };
    let power = exponent.max(1) - 1023 - 52;
    let (magnitude, low) = if power < -52 {
        (0, 0)
    } else if power < 0 {
        let whole = significand / (1 << -power);
        (whole.min(4) as usize, whole as u16)
    } else if power < 16 {
        let whole = u128::from(significand) * (1 << power);
        (4, whole as u16)
    } else {
        (4, 0)
    };
    (
        if negative && magnitude != 0 {
            4 - magnitude
        } else {
            magnitude
        },
        if negative {
            0_u16.wrapping_sub(low)
        } else {
            low
        },
    )
}

fn js_number(bits: u64) -> String {
    let number = f64::from_bits(bits);
    if number.is_nan() {
        "NaN".into()
    } else if number == f64::INFINITY {
        "Infinity".into()
    } else if number == f64::NEG_INFINITY {
        "-Infinity".into()
    } else {
        format!("{number:e}")
    }
}

#[test]
fn binary64_truncation_and_endpoints_match_exact_rational() {
    // SCN-15. Split the 20,480 encodings across normal admitted Scripts so
    // each remains well under the native source and argument size limits.
    let encodings: Vec<_> = (0..=1)
        .flat_map(|sign| {
            (0..=2047).flat_map(move |exponent| {
                [0, 1, 65_535, 65_536, (1 << 52) - 1]
                    .map(|fraction| (sign << 63) | (exponent << 52) | fraction)
            })
        })
        .collect();
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_string_code_units_compartment(&mut group, 1, &[]).unwrap();
    for (batch, encodings) in encodings.chunks(128).enumerate() {
        let mut inputs = Vec::new();
        let mut ends = Vec::new();
        let mut expected = Vec::new();
        for bits in encodings {
            inputs.push(js_number(*bits));
            let (endpoint, unit) = exact_binary64(*bits);
            ends.push(endpoint.to_string());
            expected.push(unit);
        }
        let source = format!(
            r#"{{
                const xs = [{}];
                const ends = [{}];
                const starts = ['', 'a', 'ab', 'abc', 'abcd'];
                const tails = ['abcd', 'bcd', 'cd', 'd', ''];
                for (let i = 0; i < xs.length; i++) {{
                    if ('abcd'.slice(xs[i]) !== tails[ends[i]]
                        || 'abcd'.slice(0, xs[i]) !== starts[ends[i]]) throw i;
                }}
                Reflect.apply(String.fromCharCode, undefined, xs);
            }}"#,
            inputs.join(","),
            ends.join(",")
        );
        install(&mut group, &source);
        let found = completed(&mut group, &source, BUDGET).1;
        assert_eq!(found, Value::String(expected), "binary64 batch {batch}");
    }
}
