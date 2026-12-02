//! Locked-profile source probes for Number exponentiation and its work boundaries.

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, NextHead, Publication, Store, StoreGroup, EXPONENTIATION_FORMAT},
    vm::{
        create_exponentiation_compartment, run_delivery, DeliveryProgress, Endowment,
        FuelAccounting,
    },
};

const PROFILE: ScriptProfile = ScriptProfile::Exponentiation;
const BUDGET: u64 = 1_000_000;
const EMIT: u32 = 21;

fn provision(group: &mut impl StoreGroup) {
    create_exponentiation_compartment(
        group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: EMIT,
        }],
    )
    .unwrap();
}

fn install(group: &mut impl StoreGroup, source: &str) {
    let artifact =
        compile_artifact_for_profile(source, PROFILE).unwrap_or_else(|e| panic!("{e:?}: {source}"));
    install_for_profile(group, 1, &artifact, PROFILE).unwrap();
}

fn deliver(group: &mut impl StoreGroup, source: &str, budget: u64) -> FuelAccounting {
    let progress = run_delivery(group, 1, source, budget).unwrap();
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("{progress:?}: {source}");
    };
    assert_eq!(fuel.schedule, "pigiron-script-work-21");
    fuel
}

fn commit(group: impl StoreGroup, revision: &str) {
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version: EXPONENTIATION_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[],
        ),
        Publication::Committed(_)
    ));
}

fn outputs(store: &impl Store, revision: &str) -> Vec<Vec<u8>> {
    let head = store.snapshot().unwrap().unwrap();
    store
        .batch(&head, revision)
        .unwrap()
        .unwrap_or_default()
        .into_iter()
        .map(|record| {
            assert_eq!(record.tag, EMIT);
            record.payload
        })
        .collect()
}

fn check(source: &str, count: usize) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group);
    install(&mut group, source);
    deliver(&mut group, source, BUDGET);
    commit(group, "tested");
    assert_eq!(outputs(&store, "tested"), [vec![1; count]]);
}

#[test]
fn operand_expressions_finish_before_ordered_numeric_conversion() {
    check(
        r#"
        let trace = '';
        function operand(raw, converted, value) {
            trace += raw;
            return {
                [Symbol.toPrimitive](hint) {
                    trace += hint === 'number' ? converted : '!';
                    return value;
                }
            };
        }
        const chain = operand('A', 'a', 2) ** operand('B', 'b', 3) ** operand('C', 'c', 2);
        const order = trace;
        trace = '';
        const marker = {};
        const getter = {
            get [Symbol.toPrimitive]() { trace += 'G'; throw marker; }
        };
        const method = {
            valueOf() { trace += 'M'; throw marker; }
        };
        const symbol = {
            valueOf() { trace += 'S'; return Symbol('coerced'); }
        };
        let exact = 0, types = 0;
        try { getter ** operand('R', 'r', 2); } catch (e) { if (e === marker) exact++; }
        try { operand('L', 'l', 2) ** method; } catch (e) { if (e === marker) exact++; }
        try { symbol ** operand('R', 'r', 2); } catch (e) { if (e instanceof TypeError) types++; }
        try { operand('L', 'l', 2) ** Symbol.iterator; } catch (e) { if (e instanceof TypeError) types++; }
        try { operand('X', 'x', 2) ** (function () { throw marker; })(); }
        catch (e) { if (e === marker) exact++; }
        emit(new Uint8Array([
            chain === 512, order === 'ABCbca',
            exact === 3, types === 2, trace === 'RGLlMRSLlX',
            '\uFEFF0x10' ** ' 2 ' === 256,
            '\uD800' ** 2 !== '\uD800' ** 2,
            2 ** -2 === 0.25
        ]));
        "#,
        8,
    );
}

#[test]
fn ordinary_and_super_assignments_preserve_reference_and_strict_write_phase() {
    check(
        r#"
        let trace = '', hits = 0, written;
        const marker = {};
        const left = { valueOf() { trace += 'l'; return 2; } };
        const right = { valueOf() { trace += 'r'; return 3; } };
        const start = {
            get x() { trace += 'G'; return left; },
            set x(v) { trace += '!'; },
        };
        const finish = {
            set x(v) {
                trace += this === o ? 'S' : '!';
                written = v;
                return 99;
            }
        };
        const o = { __proto__: start };
        const key = {
            [Symbol.toPrimitive](hint) {
                trace += hint === 'string' ? 'K' : '!';
                hits++;
                return hits === 1 ? 'x' : 'wrong';
            }
        };
        function receiver() { trace += 'O'; return o; }
        function index() { trace += 'I'; return key; }
        function rhs() {
            trace += 'R';
            Object.setPrototypeOf(o, finish);
            return right;
        }
        const result = receiver()[index()] **= rhs();
        const order = trace;
        trace = '';
        const s = Symbol('key');
        const holder = { [s]: -0 };
        const symbolKey = { toString() { trace += 'Y'; return s; } };
        const signed = holder[symbolKey] **= 3;
        const readonly = Object.freeze({ x: left });
        const throwing = {
            get x() { trace += 'G'; throw marker; },
            set x(v) { trace += '!'; }
        };
        const setter = {
            get x() { trace += 'g'; return left; },
            set x(v) { trace += 's'; throw marker; }
        };
        const constant = left;
        let exact = 0, types = 0, references = 0;
        try { null[(trace += 'N', key)] **= (trace += '!', 2); }
        catch (e) { if (e instanceof TypeError) types++; }
        try { throwing.x **= (trace += '!', 2); } catch (e) { if (e === marker) exact++; }
        try { setter.x **= right; } catch (e) { if (e === marker) exact++; }
        try { readonly.x **= right; } catch (e) { if (e instanceof TypeError) types++; }
        try { constant **= right; } catch (e) { if (e instanceof TypeError) types++; }
        try { missing **= (trace += '!', 2); } catch (e) { if (e instanceof ReferenceError) references++; }
        try { future **= (trace += '!', 2); } catch (e) { if (e instanceof ReferenceError) references++; }
        let future = 2;
        const stable = { x: 2 };
        try { stable.x **= (function () { trace += 'E'; throw marker; })(); }
        catch (e) { if (e === marker) exact++; }
        const superBase = {
            get x() { trace += 'B'; return 2; },
            set x(v) { trace += this === effective ? 'W' : '!'; this.saved = v; }
        };
        const home = {
            __proto__: superBase,
            run() {
                return super.x **= (Object.setPrototypeOf(home, finish), 3);
            }
        };
        const effective = {};
        const superResult = home.run.call(effective);
        const bytes = new Uint8Array([2]);
        const byteResult = bytes[0] **= 8;
        let primitiveFailure = false;
        try { '2'[0] **= right; } catch (e) { primitiveFailure = e instanceof TypeError; }
        emit(new Uint8Array([
            order === 'OIKGRlrS', hits === 1,
            result === 8 && written === 8 && !('wrong' in o),
            1 / signed === -Infinity && 1 / holder[s] === -Infinity,
            exact === 3 && types === 3 && references === 2,
            stable.x === 2 && future === 2,
            superResult === 8 && effective.saved === 8,
            byteResult === 256 && bytes[0] === 0,
            primitiveFailure && trace === 'YNGglrslrlrEBWr'
        ]));
        "#,
        9,
    );
}

#[test]
fn math_pow_uses_the_same_conversion_and_ignores_this_and_extra_arguments() {
    check(
        r#"
        let trace = '';
        const marker = {};
        const callee = Math.pow;
        const left = { valueOf() { trace += 'L'; return NaN; } };
        const right = { valueOf() { trace += 'R'; return 2; } };
        const bad = { valueOf() { trace += 'B'; throw marker; } };
        const unused = { valueOf() { trace += '!'; return 7; } };
        const bound = callee.bind(unused, 3);
        const borrowed = { pow: callee };
        const nan = borrowed.pow(left, right, (trace += 'A', unused));
        let exact = 0, errors = 0;
        try { callee.call(unused, bad, right); } catch (e) { if (e === marker) exact++; }
        try { callee(NaN, bad); } catch (e) { if (e === marker) exact++; }
        try { new Math.pow((trace += 'C', left), right); }
        catch (e) { if (e instanceof TypeError) errors++; }
        try { Math.pow(2, Symbol.iterator); }
        catch (e) { if (e instanceof TypeError) errors++; }
        emit(new Uint8Array([
            trace === 'ALRBBC', exact === 2 && errors === 2,
            nan !== nan && Math.pow() !== Math.pow(),
            Math.pow(2) !== Math.pow(2) && Math.pow(undefined, 0) === 1,
            callee.call(unused, 2, 3) === 8,
            callee.apply(unused, [2, 4]) === 16,
            bound(...[2, unused]) === 9,
            borrowed.pow(...[2, 5]) === 32,
            callee.name === 'pow' && callee.length === 2
        ]));
        "#,
        9,
    );
}

#[test]
fn numeric_conversion_and_kernel_work_match_each_attempted_phase() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group);
    for (ordinary, power, delta) in [
        ("2 * 3", "2 ** 3", 3),
        ("NaN * 0", "NaN ** 0", 3),
        ("0 * Infinity", "0 ** Infinity", 3),
        ("Symbol.iterator * 2", "Symbol.iterator ** 2", 1),
        ("2 * Symbol.iterator", "2 ** Symbol.iterator", 2),
        ("Math.imul(2, 3)", "Math.pow(2, 3)", 0),
        (
            "Math.imul(Symbol.iterator, 2)",
            "Math.pow(Symbol.iterator, 2)",
            0,
        ),
        (
            "Math.imul(2, Symbol.iterator)",
            "Math.pow(2, Symbol.iterator)",
            0,
        ),
    ] {
        install(&mut group, ordinary);
        install(&mut group, power);
        let baseline = deliver(&mut group, ordinary, BUDGET).consumed;
        let required = baseline + delta;
        assert!(
            matches!(
                run_delivery(&mut group, 1, power, required - 1).unwrap(),
                DeliveryProgress::FuelExhausted { .. }
            ),
            "{power}"
        );
        let exact = deliver(&mut group, power, required);
        assert_eq!(exact.consumed, required, "{power}");
        assert_eq!(exact.remaining, 0, "{power}");
    }
    install(&mut group, "2");
    let numeric_literal = deliver(&mut group, "2", BUDGET).consumed;
    let numeric_power = deliver(&mut group, "2 ** 3", BUDGET).consumed;
    for len in [64, 65, 128, 129] {
        let literal = format!("'{}2'", " ".repeat(len - 1));
        let base = format!("{literal} ** 3");
        let exponent = format!("2 ** {literal}");
        for source in [&literal, &base, &exponent] {
            install(&mut group, source);
        }
        let string_literal = deliver(&mut group, &literal, BUDGET).consumed;
        let conversion = len.div_ceil(64) as u64;
        let required = numeric_power + (string_literal - numeric_literal) + conversion;
        assert_eq!(deliver(&mut group, &base, BUDGET).consumed, required);
        assert_eq!(deliver(&mut group, &exponent, BUDGET).consumed, required);
    }
}

#[test]
fn one_credit_below_measured_write_delivery_rolls_back_and_retries_in_place() {
    const SETUP: &str = "
        let journal = 0;
        function record(tag) { emit(new Uint8Array([++journal, tag])); }
        const base = { valueOf() { record(2); return 2; } };
        const exponent = { valueOf() { record(3); return 3; } };
        let saved = 0;
        const receiver = {
            get x() { record(1); return base; },
            set x(v) { saved = v; record(v); }
        };
    ";
    const RUN: &str = "receiver.x **= exponent;";
    const OBSERVE: &str = "emit(new Uint8Array([journal, saved]));";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group);
    for source in [SETUP, RUN, OBSERVE] {
        install(&mut group, source);
    }
    deliver(&mut group, SETUP, BUDGET);
    commit(group, "prepared");

    let mut measured = store.begin(Some("prepared")).unwrap();
    let required = deliver(&mut measured, RUN, BUDGET).consumed;
    measured.discard().unwrap();

    let mut attempt = store.begin(Some("prepared")).unwrap();
    assert!(matches!(
        run_delivery(&mut attempt, 1, RUN, required - 1).unwrap(),
        DeliveryProgress::FuelExhausted { fuel } if fuel.remaining == 0
    ));
    deliver(&mut attempt, OBSERVE, BUDGET);
    let retry = deliver(&mut attempt, RUN, required);
    assert_eq!(retry.consumed, required);
    assert_eq!(retry.remaining, 0);
    deliver(&mut attempt, OBSERVE, BUDGET);
    commit(attempt, "retried");
    assert_eq!(
        outputs(&store, "retried"),
        [
            vec![0, 0],
            vec![1, 1],
            vec![2, 2],
            vec![3, 3],
            vec![4, 8],
            vec![4, 8],
        ]
    );
}

// Classification, finite, reduction interval and scaling vectors from
// gen/number-power/check/checks.rs.
#[rustfmt::skip]
const VECTORS: &[(u64, u64, u64)] = &[
    (0x7ff8_0000_0000_0042, 0x4000_0000_0000_0000, 0x7ff8_0000_0000_0000),
    (0x8000_0000_0000_0000, 0x4008_0000_0000_0000, 0x8000_0000_0000_0000),
    (0xfff0_0000_0000_0000, 0xbfe0_0000_0000_0000, 0x0000_0000_0000_0000),
    (0xbff0_0000_0000_0000, 0x433f_ffff_ffff_ffff, 0xbff0_0000_0000_0000),
    (0x4000_0000_0000_0000, 0xbfe0_0000_0000_0000, 0x3fe6_a09e_667f_3bcc),
    (0x3ff0_0000_0000_0001, 0x4330_0000_0000_0000, 0x4005_bf0a_8b14_5768),
    (0x3fef_ffff_ffff_ffff, 0x4340_0000_0000_0000, 0x3fd7_8b56_362c_ef38),
    (0x3ff3_988f_0000_0000, 0xc022_4000_0000_0000, 0x3fc4_20a6_a2d4_5ef2),
    (0x3ffb_b67a_0000_0001, 0x402b_8000_0000_0000, 0x409d_c973_e646_fac7),
    (0x4000_0000_0000_0000, 0xc090_cbff_ffff_ffff, 0x0000_0000_0000_0001),
    (0xc000_0000_0000_0000, 0xc090_cc00_0000_0000, 0x8000_0000_0000_0000),
    (0x7fef_ffff_ffff_ffff, 0x3ff0_0000_0000_0001, 0x7ff0_0000_0000_0000),
];

fn number_literal(bits: u64) -> String {
    let value = f64::from_bits(bits);
    if value.is_nan() {
        "NaN".into()
    } else if value == f64::INFINITY {
        "Infinity".into()
    } else if value == f64::NEG_INFINITY {
        "(-Infinity)".into()
    } else {
        format!("({value:?})")
    }
}

fn power_sources(base: u64, exponent: u64) -> [String; 3] {
    let base = number_literal(base);
    let exponent = number_literal(exponent);
    [
        format!("{base} ** {exponent}"),
        format!("({{x: {base}}}).x **= {exponent}"),
        format!("Math.pow({base}, {exponent})"),
    ]
}

#[test]
fn kernel_vectors_agree_across_all_three_guest_entry_points() {
    use std::fmt::Write;
    let mut source = String::from(
        "function same(x, y) {
            return x === y ? x !== 0 || 1 / x === 1 / y : x !== x && y !== y;
         }
         emit(new Uint8Array([",
    );
    for &(base, exponent, expected) in VECTORS {
        for operation in power_sources(base, exponent) {
            write!(source, "same(({operation}), {}),", number_literal(expected)).unwrap();
        }
    }
    source.push_str("]));");
    check(&source, VECTORS.len() * 3);
}

#[cfg(feature = "conformance-cli")]
#[test]
fn all_three_entry_points_return_exact_result_bits_including_canonical_nan() {
    use pigiron::{
        heap::Value,
        vm::{evaluate, Evaluation},
    };

    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group);
    for &(base, exponent, expected) in VECTORS {
        for source in power_sources(base, exponent) {
            install(&mut group, &source);
            let (_, result) = evaluate(&mut group, 1, &source, BUDGET).unwrap();
            let Some(Evaluation::Completed(Value::Number(actual))) = result else {
                panic!("{source}: {result:?}");
            };
            assert_eq!(actual.to_bits(), expected, "{source}");
        }
    }
}
