//! Locked-profile source probes for Number bitwise operators and its work boundaries.

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, NextHead, Publication, Store, StoreGroup, BITWISE_FORMAT},
    vm::{create_bitwise_compartment, run_delivery, DeliveryProgress, Endowment, FuelAccounting},
};

const PROFILE: ScriptProfile = ScriptProfile::Bitwise;
const BUDGET: u64 = 1_000_000;
const EMIT: u32 = 21;

fn provision(group: &mut impl StoreGroup) {
    create_bitwise_compartment(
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
    assert_eq!(fuel.schedule, "pigiron-script-work-22");
    fuel
}

fn commit(group: impl StoreGroup, revision: &str) {
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version: BITWISE_FORMAT.into(),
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
fn evaluates_reads_before_ordered_numeric_conversions() {
    check(
        r#"
        let trace = '';
        const marker = {};
        function value(label, number) {
            return {
                [Symbol.toPrimitive](hint) {
                    trace += hint === 'number' ? label : '!';
                    if (number === marker) throw marker;
                    return number;
                }
            };
        }
        const reads = {
            get a() { trace += 'A'; return value('a', NaN); },
            get b() { trace += 'B'; return value('b', 7); },
            get c() { trace += 'C'; return value('c', marker); },
            get d() { trace += 'D'; throw marker; },
            get e() { trace += 'E'; return value('e', Symbol.iterator); },
        };
        const nan = reads.a | reads.b;
        const order = trace === 'ABab';
        trace = '';
        let rhsThrows;
        try { reads.a & reads.d; } catch (e) { rhsThrows = e === marker; }
        const rhsOrder = trace === 'AD';
        trace = '';
        let lhsThrows;
        try { reads.c << reads.b; } catch (e) { lhsThrows = e === marker; }
        const lhsOrder = trace === 'CBc';
        trace = '';
        let symbolThrows;
        try { ~reads.e; } catch (e) { symbolThrows = e instanceof TypeError; }
        emit(new Uint8Array([nan === 7, order, rhsThrows, rhsOrder, lhsThrows, lhsOrder,
                            symbolThrows, trace === 'Ee']));
        "#,
        8,
    );
}

#[test]
fn compound_operators_retain_the_reference_and_yield_the_number() {
    let mut source = String::from(
        r#"
        let trace = '';
        const marker = {};
        let number = -9;
        const inherited = {
            get x() { trace += 'R'; return number; },
            set x(v) { trace += 'W'; if (this !== object) throw marker; number = v; },
        };
        const object = { __proto__: inherited };
        let keyCalls = 0;
        const key = { [Symbol.toPrimitive]() { return ++keyCalls === 1 ? 'x' : 'wrong'; } };
        const symbolic = { [Symbol.toPrimitive]() { return Symbol.iterator; } };
        const symObject = { [Symbol.iterator]: -9 };
        const checks = [];
        "#,
    );
    use std::fmt::Write;
    for (op, expected) in [
        ("&", 2_i64),
        ("|", -9),
        ("^", -11),
        ("<<", -36),
        (">>", -3),
        (">>>", 1_073_741_821),
    ] {
        write!(
            source,
            r#"
            {{
                const rhs = 2;
                let name = -9;
                checks.push((name {op}= rhs) === {expected} && name === {expected});
                trace = '';
                number = -9;
                checks.push((object.x {op}= rhs) === {expected} &&
                            number === {expected} && trace === 'RW');
                trace = '';
                number = -9;
                keyCalls = 0;
                checks.push((object[key] {op}= rhs) === {expected} &&
                            number === {expected} && keyCalls === 1 && trace === 'RW');
                symObject[Symbol.iterator] = -9;
                checks.push((symObject[symbolic] {op}= rhs) === {expected} &&
                            symObject[Symbol.iterator] === {expected});
            }}
            "#
        )
        .unwrap();
    }
    source.push_str(
        r#"
        let phase = '';
        const rawKey = { toString() { phase += 'K'; return 'x'; } };
        function evaluateKey() { phase += 'E'; return rawKey; }
        function rhs() { phase += 'R'; return 1; }
        try { null[evaluateKey()] |= rhs(); }
        catch (e) { checks.push(e instanceof TypeError && phase === 'E'); }
        const readonly = Object.freeze({ x: 2 });
        try { readonly.x |= rhs(); }
        catch (e) { checks.push(e instanceof TypeError && phase === 'ER' && readonly.x === 2); }
        const boom = { get x() { return 1; }, set x(v) { if (v === 3) throw marker; } };
        try { boom.x <<= 1; boom.x |= 2; }
        catch (e) { checks.push(e === marker); }
        const changing = { get x() { phase += 'G'; return 2; } };
        changing.x |= (Object.defineProperty(changing, 'x', {
            set(v) { phase += v; }
        }), rhs());
        checks.push(phase === 'ERGR3');
        emit(new Uint8Array(checks));
        "#,
    );
    check(&source, 28);
}

// Reconstruct the whole truncated magnitude in little-endian binary digits before
// reducing it. The oracle can retain every integer bit in a finite binary64.
fn integer_word(value: f64) -> u32 {
    if !value.is_finite() {
        return 0;
    }
    let bits = value.to_bits();
    let exponent = ((bits >> 52) & 2047) as isize - 1023;
    let mut magnitude = vec![false; (exponent + 1).max(0) as usize];
    for (index, digit) in magnitude.iter_mut().enumerate() {
        let significand_bit = 52 - exponent + index as isize;
        *digit = match significand_bit {
            0..=51 => bits & (1 << significand_bit) != 0,
            52 => true,
            _ => false,
        };
    }
    let low = magnitude
        .into_iter()
        .take(32)
        .enumerate()
        .map(|(index, digit)| u32::from(digit) * 2_u32.pow(index as u32))
        .sum::<u32>();
    if value.is_sign_negative() && low != 0 {
        (0x1_0000_0000_u64 - u64::from(low)) as u32
    } else {
        low
    }
}

fn signed_word(word: u32) -> i64 {
    i64::from(word)
        - if word >= 0x8000_0000 {
            0x1_0000_0000
        } else {
            0
        }
}

fn number_literal(value: f64) -> String {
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

#[test]
fn matches_exact_number_results_with_independent_integer_reduction() {
    use std::fmt::Write;
    let mut source = String::from(
        "function same(x, y) { return x === y && (x !== 0 || 1 / x === 1 / y); }
         const checks = [];",
    );
    let pairs = [
        (0.0, -0.0),
        (-0.0, 32.0),
        (f64::NAN, f64::INFINITY),
        (f64::NEG_INFINITY, f64::NAN),
        (f64::from_bits(1), -f64::from_bits(1)),
        (-0.75, -1.0),
        (-9.75, 31.0),
        (2_147_483_647.9999998, 32.0),
        (2_147_483_648.0, 33.0),
        (4_294_967_295.9999995, -31.0),
        (-4_294_967_296.25, -33.0),
        (f64::from_bits(0x4340_0000_0000_0001), 7.0),
        (f64::from_bits(0x4520_0000_0000_0001), 0.0),
        (-f64::from_bits(0x4530_0000_0000_0001), 0.0),
        (f64::MAX, 1.0),
    ];
    for (left, right) in pairs {
        let a = integer_word(left);
        let b = integer_word(right);
        let divisor = 2_i64.pow(b % 32);
        let left = number_literal(left);
        let right = number_literal(right);
        write!(
            source,
            "checks.push(same(~{left}, {}));",
            -1 - signed_word(a)
        )
        .unwrap();
        for (op, expected) in [
            ("&", signed_word(a & b)),
            ("|", signed_word(a | b)),
            ("^", signed_word(a ^ b)),
            ("<<", signed_word((i64::from(a) * divisor) as u32)),
            (">>", signed_word(a).div_euclid(divisor)),
            (">>>", i64::from(a) / divisor),
        ] {
            write!(
                source,
                "checks.push(same({left} {op} {right}, {expected}));"
            )
            .unwrap();
        }
        let product = (u64::from(a) * u64::from(b)) as u32;
        write!(
            source,
            "checks.push(same(Math.imul({left}, {right}), {}), same(Math.clz32({left}), {}));",
            signed_word(product),
            a.leading_zeros(),
        )
        .unwrap();
    }
    source.push_str("emit(new Uint8Array(checks));");
    check(&source, pairs.len() * 9);
}

#[test]
fn meters_attempted_conversion_string_units_and_kernel() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group);
    for (baseline, bitwise, delta) in [
        ("+2", "~2", 2),
        ("+NaN", "~NaN", 2),
        ("+Symbol.iterator", "~Symbol.iterator", 1),
        ("2 * 3", "2 & 3", 3),
        ("NaN * Infinity", "NaN >>> Infinity", 3),
        ("Symbol.iterator * 2", "Symbol.iterator << 2", 1),
        ("2 * Symbol.iterator", "2 ^ Symbol.iterator", 2),
    ] {
        install(&mut group, baseline);
        install(&mut group, bitwise);
        let required = deliver(&mut group, baseline, BUDGET).consumed + delta;
        for budget in required - delta..required {
            assert!(
                matches!(
                    run_delivery(&mut group, 1, bitwise, budget).unwrap(),
                    DeliveryProgress::FuelExhausted { .. }
                ),
                "{bitwise}, budget {budget}"
            );
        }
        assert_eq!(deliver(&mut group, bitwise, required).remaining, 0);
    }
    let string = format!("'{}2'", " ".repeat(64));
    for (literal, unary, left, right) in [
        (
            String::from("2"),
            String::from("~2"),
            String::from("2 | 3"),
            String::from("3 | 2"),
        ),
        (
            string.clone(),
            format!("~{string}"),
            format!("{string} | 3"),
            format!("3 | {string}"),
        ),
    ] {
        for source in [&literal, &unary, &left, &right] {
            install(&mut group, source);
        }
        let overhead = if literal == "2" { 0 } else { 2 };
        let literal_cost = deliver(&mut group, &literal, BUDGET).consumed;
        for (source, fixed) in [(&unary, 3), (&left, 5), (&right, 5)] {
            let cost = literal_cost + fixed + overhead;
            for budget in cost - (overhead + 1)..cost {
                assert!(
                    matches!(
                        run_delivery(&mut group, 1, source, budget).unwrap(),
                        DeliveryProgress::FuelExhausted { .. }
                    ),
                    "{source}, budget {budget}"
                );
            }
            assert_eq!(deliver(&mut group, source, cost).remaining, 0);
        }
    }
}

#[test]
fn rollback_across_compound_conversion_and_write_boundaries() {
    const SETUP: &str = "
        let journal = 0;
        function record(tag) { emit(new Uint8Array([++journal, tag])); }
        const left = { valueOf() { record(2); return 2; } };
        const right = { valueOf() { record(3); return 3; } };
        let saved = 0;
        const receiver = {
            get x() { record(1); return left; },
            set x(v) { saved = v; record(v); }
        };
    ";
    const RUN: &str = "receiver.x <<= right;";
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
    commit(measured, "measured");
    assert_eq!(
        outputs(&store, "measured"),
        [vec![1, 1], vec![2, 2], vec![3, 3], vec![4, 16]]
    );

    let retry_store = MemoryStore::new();
    let mut group = retry_store.begin(None).unwrap();
    provision(&mut group);
    for source in [SETUP, RUN, OBSERVE] {
        install(&mut group, source);
    }
    deliver(&mut group, SETUP, BUDGET);
    for budget in 0..required {
        assert!(
            matches!(
                run_delivery(&mut group, 1, RUN, budget).unwrap(),
                DeliveryProgress::FuelExhausted { .. }
            ),
            "budget {budget}"
        );
    }
    deliver(&mut group, OBSERVE, BUDGET);
    let fuel = deliver(&mut group, RUN, required);
    assert_eq!(fuel.consumed, required);
    assert_eq!(fuel.remaining, 0);
    deliver(&mut group, OBSERVE, BUDGET);
    commit(group, "retried");
    assert_eq!(
        outputs(&retry_store, "retried"),
        [
            vec![0, 0],
            vec![1, 1],
            vec![2, 2],
            vec![3, 3],
            vec![4, 16],
            vec![4, 16],
        ]
    );
}
