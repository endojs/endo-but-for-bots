#![forbid(unsafe_code)]

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, NextHead, Publication, Store, StoreGroup, BOXED_SCALARS_FORMAT},
    vm::{create_boxed_scalars_compartment, run_delivery, DeliveryProgress, Endowment},
};

fn check(source: &str, expected: &[u8]) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group, &[source]);
    consumed(&mut group, source, 1_000_000);
    publish(group, "assert");
    assert_eq!(payloads(&store, "assert"), [expected]);
}

#[test]
fn constructors_keep_conversion_order_and_predicates_never_coerce() {
    check(
        r#"
        const sentinel = {};
        let calls = 0, caught = false;
        const operand = { [Symbol.toPrimitive](hint) {
            if (hint !== "number") throw 0;
            calls++; return -0;
        } };
        const poison = { valueOf() { throw sentinel; } };
        const finite = Number.isFinite, boolean = Boolean, number = Number;
        const wrapped = new (number.bind(null, operand))();
        try { new Number(poison); } catch (e) { caught = e === sentinel; }
        emit(new Uint8Array([
            1 / number() === Infinity && Number.isNaN(number(undefined)),
            boolean(poison) && !boolean() && !boolean(0/0) && boolean("0"),
            1 / wrapped.valueOf() === -Infinity && calls === 1 && caught,
            !finite(poison) && !finite(wrapped) && !Number.isNaN(poison),
            Number.isInteger(-0) && !Number.isInteger(0.5) && !Number.isInteger(Infinity),
            Number.isSafeInteger(Number.MAX_SAFE_INTEGER) && !Number.isSafeInteger(9007199254740992),
            Number.MIN_VALUE > 0 && Number.MIN_VALUE / 2 === 0 && Number.EPSILON === 2 ** -52,
            Number.isNaN(Number.NaN) && Number.NEGATIVE_INFINITY === -Infinity
        ]));
    "#,
        &[1; 8],
    );
}

#[test]
fn brands_and_explicit_own_overrides_survive_prototype_changes() {
    check(
        r#"
        const n = Object(-0), b = Object(false);
        const nValue = Number.prototype.valueOf, bValue = Boolean.prototype.valueOf;
        const tag = Object.prototype.toString;
        let bad = false, inheritedWrite = false;
        try { nValue.call(Object.create(Number.prototype)); } catch (e) { bad = e instanceof TypeError; }
        try { b.toString = () => "wrong"; } catch (e) { inheritedWrite = e instanceof TypeError; }
        Object.setPrototypeOf(n, null);
        Object.defineProperty(b, "valueOf", { value() { return 7; } });
        const m = new Map(); m.set(n, 1); m.set(0, 2); m.set(Object(-0), 3);
        emit(new Uint8Array([
            n !== Object(-0) && b !== Object(false) && Object(b) === b,
            1 / nValue.call(n) === -Infinity && 1 / nValue.call(Number.prototype) === Infinity,
            bValue.call(b) === false && bValue.call(Boolean.prototype) === false,
            tag.call(n) === "[object Number]" && tag.call(b) === "[object Boolean]",
            bad && inheritedWrite && +b === 7 && Boolean(b),
            m.size === 3 && m.get(n) === 1 && m.get(-0) === 2,
            Object.getOwnPropertyNames(n).length === 0 && Object.keys(b).length === 0
        ]));
    "#,
        &[1; 7],
    );
}

#[test]
fn primitive_member_access_and_radix_validation_preserve_guest_effect_order() {
    check(
        r#"
        let calls = 0, brandError = false, rangeError = false;
        const radix = { valueOf() { calls++; return 16; } };
        const text = Number.prototype.toString;
        try { text.call(false, radix); } catch (e) { brandError = e instanceof TypeError; }
        const first = calls;
        const formatted = text.call(new Number(255), radix);
        try { text.call(0/0, 37); } catch (e) { rangeError = e instanceof RangeError; }
        emit(new Uint8Array([
            brandError && first === 0 && calls === 1 && rangeError,
            formatted === "ff" && (10.5).toString(2) === "1010.1",
            true.toString() === "true" && false.valueOf() === false,
            (-0).toString(36) === "0" && (1e21).toString() === "1e+21",
            (Number.MIN_VALUE).toString(2).length === 1076
        ]));
    "#,
        &[1; 5],
    );
}

fn provision(group: &mut impl StoreGroup, scripts: &[&str]) {
    create_boxed_scalars_compartment(
        group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 23,
        }],
    )
    .unwrap();
    let profile = ScriptProfile::BoxedScalars;
    for source in scripts {
        let artifact = compile_artifact_for_profile(source, profile).unwrap();
        install_for_profile(group, 1, &artifact, profile).unwrap();
    }
}

fn consumed(group: &mut impl StoreGroup, source: &str, budget: u64) -> u64 {
    let progress = run_delivery(group, 1, source, budget).unwrap();
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("{source}: {progress:?}");
    };
    assert_eq!(fuel.schedule, "pigiron-script-work-23");
    fuel.consumed
}

fn publish(group: impl StoreGroup, revision: &str) {
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version: BOXED_SCALARS_FORMAT.into(),
                consumer: vec![],
            },
            &[]
        ),
        Publication::Committed(_)
    ));
}

fn payloads(store: &MemoryStore, revision: &str) -> Vec<Vec<u8>> {
    let head = store.snapshot().unwrap().unwrap();
    store
        .batch(&head, revision)
        .unwrap()
        .unwrap_or_default()
        .into_iter()
        .map(|record| {
            assert_eq!(record.tag, 23);
            record.payload
        })
        .collect()
}

#[test]
fn formatter_debits_kernel_bound_before_string_result_work() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group, &[]);
    for (input, extra) in [
        ("-0", 0),
        ("NaN", 0),
        ("Infinity", 0),
        ("1", 1),
        ("256", 1),
        ("512", 2),
        // The least subnormal has exponent -1074 and 1,076 code units in binary.
        ("Number.MIN_VALUE", 18 + 16),
        // Maximum finite has exponent 1023 and 1,024 code units in binary.
        ("Number.MAX_VALUE", 17 + 15),
    ] {
        let decimal = format!("Number.prototype.toString.call({input}, 10);");
        let binary = format!("Number.prototype.toString.call({input}, 2);");
        let profile = ScriptProfile::BoxedScalars;
        for source in [&decimal, &binary] {
            let artifact = compile_artifact_for_profile(source, profile).unwrap();
            install_for_profile(&mut group, 1, &artifact, profile).unwrap();
        }
        let decimal = consumed(&mut group, &decimal, 100_000);
        let binary = consumed(&mut group, &binary, 100_000);
        assert_eq!(binary - decimal, extra, "{input}");
    }
}

#[test]
fn conversion_allocation_and_formatter_failures_roll_back_for_exact_budget_replay() {
    const SETUP: &str = "
        let journal = 0, saved;
        const input = { valueOf() {
            journal++;
            emit(new Uint8Array([journal]));
            return Number.MIN_VALUE;
        } };
        const radix = { valueOf() {
            journal++;
            emit(new Uint8Array([journal]));
            return 2;
        } };
    ";
    const RUN: &str = "
        saved = new Number(input);
        emit(new Uint8Array([
            ++journal, saved.valueOf() === Number.MIN_VALUE,
            saved.toString(radix).length === 1076
        ]));
    ";
    const OBSERVE: &str = "
        emit(new Uint8Array([journal, saved === undefined]));
    ";

    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group, &[SETUP, RUN, OBSERVE]);
    consumed(&mut group, SETUP, 100_000);
    publish(group, "prepared");

    let mut group = store.begin(Some("prepared")).unwrap();
    let required = consumed(&mut group, RUN, 100_000);
    group.discard().unwrap();
    assert_eq!(store.snapshot().unwrap().unwrap().revision, "prepared");

    let mut group = store.begin(Some("prepared")).unwrap();
    for budget in 0..required {
        assert!(
            matches!(
                run_delivery(&mut group, 1, RUN, budget).unwrap(),
                DeliveryProgress::FuelExhausted { .. }
            ),
            "budget {budget}"
        );
    }
    consumed(&mut group, OBSERVE, 100_000);
    assert_eq!(consumed(&mut group, RUN, required), required);
    consumed(&mut group, OBSERVE, 100_000);
    publish(group, "replayed");
    assert_eq!(
        payloads(&store, "replayed"),
        [vec![0, 1], vec![1], vec![3], vec![2, 1, 1], vec![3, 0]]
    );
}

#[test]
fn boxed_values_use_real_method_lookup_and_ordinary_descriptors() {
    check(
        r#"
        const n = new Number(10), b = new Boolean(false);
        const sentinel = {};
        const tag = Object.prototype.toString;
        let seen, failure, assigned;
        const parent = {
            __proto__: Number.prototype,
            get [Symbol.toStringTag]() { seen = this; return "Custom"; },
            set prop(value) { assigned = [this, value]; },
        };
        Object.setPrototypeOf(n, parent);
        n.prop = 19;
        const custom = tag.call(n);
        const usedReceiver = seen === n;
        Object.defineProperty(n, Symbol.toStringTag, { get() { throw sentinel; } });
        try { tag.call(n); } catch (e) { failure = e; }
        Object.defineProperty(n, "toString", { value() { return "key"; } });
        Object.defineProperty(b, "valueOf", { value() { return 7; } });
        const object = { [n]: 22 };
        const primitiveMethod = Object.getOwnPropertyDescriptor(Number.prototype, "toString");
        const constructor = Object.getOwnPropertyDescriptor(Boolean, "prototype");
        let symbolError, primitiveAssignment;
        try { Number(Symbol()); } catch (e) { symbolError = e instanceof TypeError; }
        try { (10).valueOf = 1; } catch (e) { primitiveAssignment = e instanceof TypeError; }
        Object.defineProperty(n, "0", { value: 4 });
        Object.defineProperty(n, "length", { value: 1 });
        const mapped = Array.prototype.map.call(n, (entry, index, arrayLike) =>
            entry === 4 && index === 0 && arrayLike === n
        );
        emit(new Uint8Array([
            custom === "[object Custom]" && usedReceiver && failure === sentinel,
            assigned[0] === n && assigned[1] === 19 && !Object.prototype.hasOwnProperty.call(n, "prop"),
            object.key === 22 && String(n) === "key" && Number(n) === 10,
            -b === -7 && b + 1 === 8 && b * 2 === 14,
            primitiveMethod.value === Number.prototype.toString && !primitiveMethod.writable &&
                !primitiveMethod.enumerable && !primitiveMethod.configurable,
            constructor.value === Boolean.prototype && !constructor.writable &&
                !constructor.enumerable && !constructor.configurable,
            tag.call(Object.create(Number.prototype)) === "[object Object]" &&
                tag.call(Number.prototype) === "[object Number]" &&
                tag.call(true) === "[object Boolean]",
            mapped.length === 1 && mapped[0] && symbolError && primitiveAssignment
        ]));
    "#,
        &[1; 8],
    );
}
