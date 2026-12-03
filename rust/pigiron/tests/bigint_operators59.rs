//! Guest-facing qualification of the profile 59 BigInt operators.
#![forbid(unsafe_code)]
#![cfg(feature = "conformance-cli")]

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, Store},
    vm::{
        create_bigint_comparisons_compartment, create_bigint_operators_compartment, evaluate,
        DeliveryProgress, Evaluation, FuelAccounting, GuestError,
    },
};

const PREDECESSOR: ScriptProfile = ScriptProfile::BigIntComparisons58;
const PROFILE: ScriptProfile = ScriptProfile::BigIntOperators59;
const FUEL: u64 = 4_000_000;

fn evaluate_profile(
    profile: ScriptProfile,
    source: &str,
    budget: u64,
) -> (DeliveryProgress, Option<Evaluation>) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    match profile {
        PREDECESSOR => create_bigint_comparisons_compartment(&mut group, 1, &[]).unwrap(),
        PROFILE => create_bigint_operators_compartment(&mut group, 1, &[]).unwrap(),
        _ => panic!("unexpected qualification profile"),
    };
    let code = compile_artifact_for_profile(source, profile).unwrap();
    install_for_profile(&mut group, 1, &code, profile).unwrap();
    evaluate(&mut group, 1, source, budget).unwrap()
}

fn succeeds(profile: ScriptProfile, source: &str, budget: u64) -> FuelAccounting {
    let result = evaluate_profile(profile, source, budget);
    let (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(Value::Bool(true)))) =
        result
    else {
        panic!("{profile:?} guest at {budget} credits: {result:?}");
    };
    assert_eq!(fuel.schedule, profile.schedule());
    fuel
}

// req: BIGINT-OPERATORS-COERCE-1, BIGINT-OPERATORS-ABI-1, BIGINT-OPERATORS-MATH-POW-1
#[test]
fn predecessor_keeps_unsupported_bigint_paths_and_number_work() {
    for source in [
        "~1n;",
        "1n & 2n;",
        "1n | 2n;",
        "1n ^ 2n;",
        "1n << 2n;",
        "1n >> 2n;",
        "1n ** 2n;",
    ] {
        assert!(
            matches!(
                evaluate_profile(PREDECESSOR, source, FUEL),
                (
                    DeliveryProgress::Rejected,
                    Some(Evaluation::Abrupt(GuestError::Unsupported))
                )
            ),
            "{source}"
        );
    }
    let number = r#"
        let trace = '';
        const a = { [Symbol.toPrimitive](h) { trace += 'a' + h; return -2; } };
        const b = { valueOf() { trace += 'b'; return 3; } };
        const pow = Math.pow(a, b);
        const exponent = a ** b;
        pow === -8 && exponent === -8 && trace === 'anumberbanumberb' &&
            ~1 === -2 && (-1 >>> 32) === 4294967295 &&
            (17 << 34) === 68 && (-257 >> 39) === -3 &&
            (5 & 3) === 1 && (5 | 3) === 7 && (5 ^ 3) === 6;
    "#;
    let old = succeeds(PREDECESSOR, number, FUEL);
    let next = succeeds(PROFILE, number, old.consumed);
    assert_eq!((next.consumed, next.remaining), (old.consumed, 0));
}

const MATH_THROW: &str = r#"
    let trace = '';
    const left = {
        [Symbol.toPrimitive](hint) { trace += 'a:' + hint + ';'; return 3n; }
    };
    const right = {
        [Symbol.toPrimitive](hint) { trace += 'b:' + hint + ';'; throw 'right'; }
    };
    function arg(label, x) { trace += label; return x; }
    try {
        Math.pow(arg('L', left), arg('R', right), arg('X', right));
    } catch (error) {
        trace += error === 'right' ? error : error.name;
    }
"#;

// req: BIGINT-OPERATORS-COERCE-1, BIGINT-OPERATORS-MATH-POW-1
#[test]
fn math_pow_checks_tonumber_before_later_hook_but_power_uses_tonumeric() {
    succeeds(
        PREDECESSOR,
        &format!("{MATH_THROW}\ntrace === 'LRXa:number;b:number;right';"),
        FUEL,
    );
    let next = format!(
        "{MATH_THROW}
        const ordered = trace === 'LRXa:number;TypeError';
        trace = '';
        try {{ arg('L', left) ** arg('R', right); }}
        catch (error) {{ trace += error; }}
        const operator = trace === 'LRa:number;b:number;right';
        trace = '';
        const nan = {{ valueOf() {{ trace += 'n'; return NaN; }} }};
        const number = {{ valueOf() {{ trace += 'r'; return 2; }} }};
        const input = Math.pow(nan, number);
        const proceeds = Number.isNaN(input) && trace === 'nr';
        trace = '';
        const thrown = {{ valueOf() {{ trace += 't'; throw 17; }} }};
        try {{ Math.pow(thrown, number); }} catch (error) {{ trace += error; }}
        const firstThrow = trace === 't17';
        ordered && operator && proceeds && firstThrow;"
    );
    succeeds(PROFILE, &next, FUEL);
}

// req: BIGINT-OPERATORS-COERCE-1, BIGINT-OPERATORS-REFERENCE-1
#[test]
fn compound_members_keep_one_key_get_numeric_pair_and_setter() {
    // In ECMA-262 (2025) §§6.2.5.5–6, GetValue stores the converted key in
    // the Reference. PutValue uses that key even after the RHS changes name.
    let source = r#"
        let trace = '', name = 'value', state = 2n;
        const key = {
            [Symbol.toPrimitive](hint) {
                if (hint !== 'string') throw 'key hint';
                trace += 'k';
                return name;
            }
        };
        const receiver = {
            get value() {
                if (this !== receiver) throw 'receiver';
                trace += 'g';
                const old = state;
                return { [Symbol.toPrimitive](hint) {
                    if (hint !== 'number') throw 'left hint';
                    trace += 'a';
                    return old;
                } };
            },
            set value(v) {
                if (this !== receiver) throw 'receiver';
                trace += 's';
                if (v === 15n) throw 'setter';
                state = v;
            },
            get poison() { throw 'key was converted twice'; },
        };
        function rhs(v) {
            trace += 'r';
            name = 'poison';
            return { [Symbol.toPrimitive](hint) {
                if (hint !== 'number') throw 'right hint';
                trace += 'b';
                return v;
            } };
        }
        function step(action, expected) {
            trace = '';
            name = 'value';
            return action() === expected && state === expected && trace === 'kgrabs';
        }
        function fails(action, errorName, suffix) {
            trace = '';
            name = 'value';
            try { action(); } catch (error) {
                return (error === errorName || error.name === errorName) &&
                    state === 10n && trace === suffix;
            }
            return false;
        }
        step(() => receiver[key] **= rhs(3n), 8n) &&
        step(() => receiver[key] &= rhs(11n), 8n) &&
        step(() => receiver[key] |= rhs(1n), 9n) &&
        step(() => receiver[key] ^= rhs(3n), 10n) &&
        step(() => receiver[key] <<= rhs(-1n), 5n) &&
        step(() => receiver[key] >>= rhs(-1n), 10n) &&
        fails(() => receiver[key] >>>= rhs(1n), 'TypeError', 'kgrab') &&
        fails(() => receiver[key] &= rhs(1), 'TypeError', 'kgrab') &&
        fails(() => receiver[key] **= rhs(-1n), 'RangeError', 'kgrab') &&
        fails(() => receiver[key] |= rhs(5n), 'setter', 'kgrabs');
    "#;
    succeeds(PROFILE, source, FUEL);
}

// req: BIGINT-OPERATORS-COERCE-1, BIGINT-OPERATORS-REFERENCE-1
#[test]
fn private_and_super_compounds_hold_the_original_receiver() {
    let source = r#"
        let trace = '';
        class Base {
            get chosen() { trace += 'g'; return this.current; }
            set chosen(v) { trace += 's'; this.current = v; }
        }
        class Child extends Base {
            #state = Object(-3n);
            get #selected() { trace += 'p'; return this.#state; }
            set #selected(v) { trace += 'q'; this.#state = v; }
            work() {
                const right = this.#selected >>= (trace += 'r', 1n);
                const power = this.#selected **= (trace += 'r', 3n);
                try { this.#selected >>>= (trace += 'r', 1n); }
                catch (error) { trace += error.name; }
                const held = { toString() { trace += 'k'; return 'chosen'; } };
                this.current = Object(3n);
                const inherited = super[held] <<= (trace += 'r', 2n);
                return right === -2n && power === -8n && this.#state === -8n &&
                    inherited === 12n && this.current === 12n;
            }
        }
        new Child().work() && trace === 'prqprqprTypeErrorkgrs';
    "#;
    succeeds(PROFILE, source, FUEL);
}

fn literal(value: i128) -> String {
    format!("({value}n)")
}

// req: BIGINT-OPERATORS-BITWISE-1, BIGINT-OPERATORS-SHIFT-1, BIGINT-OPERATORS-POWER-1
#[test]
fn signed_operator_results_match_an_independent_integer_oracle() {
    let choices = [
        -(1i128 << 70) + 1,
        -(1i128 << 33) - 257,
        -32769,
        -257,
        -1,
        0,
        1,
        255,
        (1i128 << 32) - 1,
        (1i128 << 65) + 1,
    ];
    let mut cases = Vec::new();
    let mut check = |expression: String, expected| {
        cases.push(format!(
            "if (({expression}) !== {}) throw '{expression}';",
            literal(expected)
        ));
    };
    for a in choices {
        check(format!("~{}", literal(a)), !a);
        for b in choices {
            for (op, value) in [("&", a & b), ("|", a | b), ("^", a ^ b)] {
                check(format!("{} {op} {}", literal(a), literal(b)), value);
            }
        }
        for count in [-40i128, -9, -8, -1, 0, 1, 7, 8, 9, 40] {
            let q = count.unsigned_abs() as u32;
            let (left, right) = if count < 0 {
                (a >> q, a << q)
            } else {
                (a << q, a >> q)
            };
            check(format!("{} << {}", literal(a), literal(count)), left);
            check(format!("{} >> {}", literal(a), literal(count)), right);
        }
    }
    for base in [-257i128, -31, -2, -1, 0, 1, 2, 17, 255] {
        for exponent in 0..8 {
            check(
                format!("{} ** {}", literal(base), literal(i128::from(exponent))),
                base.pow(exponent),
            );
        }
    }
    for batch in cases.chunks(16) {
        let source = format!("'use strict';\n{}\ntrue;", batch.join("\n"));
        succeeds(PROFILE, &source, FUEL);
    }
}
