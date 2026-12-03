//! Independent strict Script witnesses for native BigInt arithmetic.
#![cfg(feature = "conformance-cli")]

use pigiron::{
    heap::{BigInt, Heap, Value},
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, NextHead, Publication, Store, StoreGroup},
    vm::{
        compartment_global, create_bigint_arithmetic_compartment,
        create_bigint_primitive_compartment, evaluate, DeliveryProgress, Endowment, Evaluation,
        GuestError,
    },
};

const PROFILE: ScriptProfile = ScriptProfile::BigIntArithmetic47;
const PREDECESSOR: ScriptProfile = ScriptProfile::BigIntPrimitive46;
const FORMAT: &str = "47";
const SCHEDULE: &str = "pigiron-script-work-47";
const LIMIT: u64 = 1_000_000;

fn install(group: &mut impl StoreGroup, profile: ScriptProfile, source: &str) {
    let artifact = compile_artifact_for_profile(source, profile)
        .unwrap_or_else(|error| panic!("compile {source:?}: {error:?}"));
    install_for_profile(group, 1, &artifact, profile).unwrap();
}

fn completes(group: &mut impl StoreGroup, source: &str, budget: u64) -> u64 {
    match evaluate(group, 1, source, budget).unwrap() {
        (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(Value::Bool(true)))) => {
            assert_eq!(fuel.schedule, SCHEDULE);
            fuel.consumed
        }
        failure => panic!("evaluate {source:?} at {budget}: {failure:?}"),
    }
}

fn check(source: &str) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_bigint_arithmetic_compartment(&mut group, 1, &[]).unwrap();
    install(&mut group, PROFILE, source);
    completes(&mut group, source, LIMIT);
}

#[test]
fn carries_signed_division_and_updates_are_exact() {
    check(
        r#"
        let x = { valueOf() { return 4n; } };
        const old = x++;
        const inverse = --x;
        let y = -0x100000000n;
        const after = --y;
        const before = y++;
        old === 4n && inverse === 4n && x === 4n &&
            after === -0x100000001n && before === after && y === -0x100000000n &&
            -0n === 0n && -9007199254740993n === -0x20000000000001n &&
            0xffffffffn + 1n === 0x100000000n &&
            0x100000000n - 1n === 0xffffffffn &&
            0x100000001n * 0x100000001n === 0x10000000200000001n &&
            -0x100000001n * 0x100000001n === -0x10000000200000001n &&
            7n / -3n === -2n && -7n / 3n === -2n && -7n / -3n === 2n &&
            -7n % 3n === -1n && 7n % -3n === 1n && -1n / 2n === 0n &&
            -0x100000005n / 0x100000001n === -1n &&
            -0x100000005n % 0x100000001n === -4n;
        "#,
    );
}

#[test]
fn coercion_hints_evaluation_and_abrupt_order_follow_the_operator() {
    check(
        r#"
        let trace = "";
        const left = { get x() { trace += "L"; return {
            [Symbol.toPrimitive](hint) { trace += "a" + hint; return 7n; }
        }; } };
        const right = { get x() { trace += "R"; return {
            [Symbol.toPrimitive](hint) { trace += "b" + hint; throw 7; }
        }; } };
        try { left.x / right.x; } catch (e) { trace += e; }
        const abrupt = trace === "LRanumberbnumber7";
        trace = "";
        const exotic = { [Symbol.toPrimitive](hint) { trace += hint; return 3n; } };
        const str = exotic + (trace += "R");
        const concatenate = str === "3R" && trace === "Rdefault";
        trace = "";
        try {
            left.x % { valueOf() { trace += "b"; return 0; } };
        } catch (e) { trace += e.name; }
        const mixed = trace === "LanumberbTypeError";
        trace = "";
        try {
            left.x % { valueOf() { trace += "b"; return 0n; } };
        } catch (e) { trace += e.name; }
        finally { trace += "F"; }
        const zero = trace === "LanumberbRangeErrorF";
        let plus = false;
        let shift = false;
        try { +{ valueOf() { return 4n; } }; }
        catch (e) { plus = e instanceof TypeError; }
        try { 4n >>> 1n; }
        catch (e) { shift = e instanceof TypeError; }
        abrupt && concatenate && mixed && zero && plus && shift;
        "#,
    );
}

#[test]
fn compound_member_key_is_converted_once_before_rhs_for_both_numeric_types() {
    check(
        r#"
        let trace = "";
        let sequence = "";
        const key = { toString() { trace += "k"; return "x"; } };
        let v = 4n;
        const obj = {
            get x() {
                trace += "g";
                return { valueOf() { trace += "c"; return v; } };
            },
            set x(value) {
                if (this !== obj) throw 1;
                trace += "s";
                v = value;
            }
        };
        const add = obj[key] += (trace += "r", 3n);
        const sub = obj[key] -= (trace += "r", 2n);
        const mul = obj[key] *= (trace += "r", 4n);
        const div = obj[key] /= (trace += "r", 3n);
        const rem = obj[key] %= (trace += "r", 4n);
        const bigint = add === 7n && sub === 5n && mul === 20n && div === 6n && rem === 2n;
        sequence = trace;
        trace = "";
        v = 4;
        const na = obj[key] += (trace += "r", 3);
        const ns = obj[key] -= (trace += "r", 2);
        const nm = obj[key] *= (trace += "r", 4);
        const nd = obj[key] /= (trace += "r", 2);
        const nr = obj[key] %= (trace += "r", 6);
        const number = na === 7 && ns === 5 && nm === 20 && nd === 10 && nr === 4;
        bigint && number && trace === sequence && trace === "kgrcskgrcskgrcskgrcskgrcs";
        "#,
    );
}

#[test]
fn identifier_references_hold_the_old_value_and_honor_the_final_write_boundary() {
    check(
        r#"
        let trace = "";
        function scoped() {
            let x = 7n;
            function replace() { x = 100n; return 3n; }
            const result = x += replace();
            return result === 10n && x === 10n;
        }
        globalThis.hold = 7n;
        function rhs() {
            Object.defineProperty(globalThis, "hold", {
                configurable: true,
                get() { trace += "g"; return 100n; },
                set(value) { trace += this === globalThis && value === 10n ? "S" : "s"; }
            });
            trace += "R";
            return 3n;
        }
        const result = hold += rhs();
        const global = result === 10n && trace === "RS" && hold === 100n && trace === "RSg";
        let y = 5n;
        try { y /= 0n; } catch (e) { if (e instanceof RangeError) y -= 2n; }
        let rejected = false;
        let conversions = 0;
        const immutable = { valueOf() { conversions += 1; return 3n; } };
        try { immutable++; } catch (e) { rejected = e instanceof TypeError; }
        let missing = false;
        try { absent += (trace += "!"); } catch (e) { missing = e instanceof ReferenceError; }
        scoped() && global && y === 3n && rejected && conversions === 1 && missing && trace === "RSg";
        "#,
    );
}

#[test]
fn private_and_super_updates_preserve_brand_and_receiver() {
    check(
        r#"
        class C {
            #x = 5n;
            f() { return [this.#x--, this.#x += 8n, this.#x]; }
        }
        class A { get x() { return this.v; } set x(value) { this.v = value; } }
        class B extends A {
            f() {
                this.v = 3n;
                const a = super.x++;
                const b = super.x *= 2n;
                return [a, b, this.v];
            }
        }
        const c = new C().f();
        const b = new B().f();
        c[0] === 5n && c[1] === 12n && c[2] === 12n &&
            b[0] === 3n && b[1] === 8n && b[2] === 8n;
        "#,
    );
}

#[test]
fn preceding_profile_keeps_arithmetic_unsupported_and_number_fuel() {
    let plain = "7 + 1 === 8 && 8 - 1 === 7 && 7 * 3 === 21 && 8 / 2 === 4 && 7 % 3 === 1;";
    let arithmetic = "7n + 1n === 8n;";
    let prior = MemoryStore::new();
    let mut old = prior.begin(None).unwrap();
    create_bigint_primitive_compartment(&mut old, 1, &[]).unwrap();
    install(&mut old, PREDECESSOR, plain);
    install(&mut old, PREDECESSOR, arithmetic);
    let (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(Value::Bool(true)))) =
        evaluate(&mut old, 1, plain, LIMIT).unwrap()
    else {
        panic!("prior Number control failed")
    };
    assert!(matches!(
        evaluate(&mut old, 1, arithmetic, LIMIT).unwrap(),
        (
            DeliveryProgress::Rejected,
            Some(Evaluation::Abrupt(GuestError::Unsupported))
        )
    ));
    let candidate = MemoryStore::new();
    let mut next = candidate.begin(None).unwrap();
    create_bigint_arithmetic_compartment(&mut next, 1, &[]).unwrap();
    install(&mut next, PROFILE, plain);
    install(&mut next, PROFILE, arithmetic);
    assert_eq!(completes(&mut next, plain, LIMIT), fuel.consumed);
    completes(&mut next, arithmetic, LIMIT);
}

const EFFECT: &str = "globalThis.mark = 1; out(new Uint8Array([47]));";
const CLEAN: &str = "globalThis.mark === undefined;";
const AFTER: &str = "mark === 2;";

#[test]
fn adapter_debits_are_atomic_and_failed_deliveries_discard_effects() {
    let add = format!("{EFFECT} try {{ 7n + 1n; }} finally {{ mark = 2; }} true;");
    let mul = add.replace("7n + 1n", "7n * 1n");
    let div = add.replace("7n + 1n", "7n / 1n");
    let modulus = add.replace("7n + 1n", "7n % 3n");
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_bigint_arithmetic_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: 47,
        }],
    )
    .unwrap();
    for source in [add.as_str(), &mul, &div, &modulus, CLEAN, AFTER] {
        install(&mut group, PROFILE, source);
    }
    let head = |revision: &str| NextHead {
        revision: revision.into(),
        format_version: FORMAT.into(),
        consumer: vec![],
    };
    assert!(matches!(
        group.commit(head("parked"), &[]),
        Publication::Committed(_)
    ));
    let cost = |source: &str| {
        let mut group = store.begin(Some("parked")).unwrap();
        let fuel = completes(&mut group, source, LIMIT);
        group.discard().unwrap();
        fuel
    };
    let add_cost = cost(&add);
    // All four results and input Values have the same tagged widths.
    assert_eq!(cost(&mul) + 1, add_cost);
    assert_eq!(cost(&div), add_cost + 254);
    assert_eq!(cost(&modulus), add_cost + 254);

    let mut group = store.begin(Some("parked")).unwrap();
    let mut partial_costs = Vec::new();
    for budget in 0..add_cost {
        let (progress, completion) = evaluate(&mut group, 1, &add, budget).unwrap();
        let DeliveryProgress::FuelExhausted { fuel } = progress else {
            panic!("add at {budget} should exhaust fuel: {progress:?}");
        };
        assert!(completion.is_none());
        partial_costs.push(fuel.consumed);
    }
    // At the adapter, the dispatch, bulk, import and result debits are
    // 1, 8, 8 and 3. Identify that ordered pattern in the guest fuel trace.
    let cuts = [
        0, 1, 1, 1, 1, 1, 1, 1, 1, 9, 9, 9, 9, 9, 9, 9, 9, 17, 17, 17,
    ];
    let matching: Vec<_> = partial_costs
        .windows(cuts.len())
        .enumerate()
        .filter_map(|(start, observed)| {
            let prefix = u64::try_from(start).unwrap();
            observed
                .iter()
                .zip(cuts)
                .all(|(&spent, delta)| spent == prefix + delta)
                .then_some(prefix)
        })
        .collect();
    assert_eq!(matching.len(), 1, "add debit cuts: {partial_costs:?}");
    completes(&mut group, CLEAN, LIMIT);
    let parked = store.snapshot().unwrap().unwrap();
    assert!(store.batch(&parked, "complete").unwrap().is_none());
    assert_eq!(completes(&mut group, &add, add_cost), add_cost);
    completes(&mut group, AFTER, LIMIT);
    assert!(matches!(
        group.commit(head("complete"), &[]),
        Publication::Committed(_)
    ));
    let done = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&done, "complete").unwrap().unwrap();
    assert_eq!(batch.len(), 1);
    assert_eq!(
        (batch[0].tag, batch[0].ordinal, batch[0].payload.as_slice()),
        (47, 0, &[47][..])
    );
}

#[test]
fn maximum_magnitude_checks_the_selected_result_and_oversize_rolls_back() {
    const WIDE_LIMIT: u64 = 60_000_000;
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_bigint_arithmetic_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: 47,
        }],
    )
    .unwrap();
    let global = compartment_global(&mut group, 1).unwrap().unwrap();
    let mut payload = vec![0xff; 131_072];
    payload[0] = 0;
    let mut heap = Heap::for_initialization(&mut group);
    for (name, sign) in [("wide", 0), ("negative", 1)] {
        payload[0] = sign;
        heap.set_property(
            global,
            &name.encode_utf16().collect::<Vec<_>>(),
            &Value::BigInt(BigInt::from_payload(&payload).unwrap()),
        )
        .unwrap();
    }
    let overflow = format!("{EFFECT} try {{ wide + 1n; }} finally {{ mark = 2; }}");
    let cancel = "wide - wide === 0n;";
    let remainder = "wide % 1n === 0n;";
    let negate = "-wide === negative;";
    for source in [overflow.as_str(), cancel, remainder, negate, CLEAN] {
        install(&mut group, PROFILE, source);
    }
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "wide".into(),
                format_version: FORMAT.into(),
                consumer: vec![]
            },
            &[],
        ),
        Publication::Committed(_)
    ));
    let head = store.snapshot().unwrap().unwrap();
    let mut group = store.begin(Some("wide")).unwrap();
    let (progress, completion) = evaluate(&mut group, 1, &overflow, WIDE_LIMIT).unwrap();
    assert!(
        matches!(progress, DeliveryProgress::ResourceExhausted { .. }),
        "{progress:?}"
    );
    assert!(completion.is_none());
    completes(&mut group, CLEAN, LIMIT);
    assert!(store.batch(&head, "after").unwrap().is_none());
    for source in [cancel, remainder, negate] {
        let exact = completes(&mut group, source, WIDE_LIMIT);
        assert!(matches!(
            evaluate(&mut group, 1, source, exact - 1).unwrap(),
            (DeliveryProgress::FuelExhausted { .. }, None)
        ));
        assert_eq!(completes(&mut group, source, exact), exact);
    }
    group.discard().unwrap();
    assert_eq!(store.snapshot().unwrap(), Some(head));
}
