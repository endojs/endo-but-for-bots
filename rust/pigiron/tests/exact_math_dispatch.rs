//! Strict source probes for Math arithmetic and ordered ToNumber dispatch.

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, NextHead, Publication, Store, StoreGroup, EXACT_MATH_FORMAT},
    vm::{create_exact_math_compartment, run_delivery, DeliveryProgress, Endowment},
};

fn check(source: &str, count: usize) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_exact_math_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 17,
        }],
    )
    .unwrap();
    let profile = ScriptProfile::ExactMath;
    let artifact = compile_artifact_for_profile(source, profile).unwrap();
    install_for_profile(&mut group, 1, &artifact, profile).unwrap();
    let progress = run_delivery(&mut group, 1, source, 100_000).unwrap();
    assert!(
        matches!(progress, DeliveryProgress::Quiescent { fuel } if fuel.schedule == "pigiron-script-work-17"),
        "{progress:?}"
    );
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "tested".into(),
                format_version: EXACT_MATH_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[],
        ),
        Publication::Committed(_)
    ));
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, "tested").unwrap().unwrap_or_default();
    assert_eq!(batch.len(), 1, "{batch:?}");
    assert_eq!(batch[0].tag, 17);
    assert_eq!(batch[0].payload, vec![1; count]);
}

#[test]
fn exact_numeric_results_are_available_through_the_native_identities() {
    check(
        r#"
        const tinyHalf = 1 / 33554432;
        const halfTie = 1 + 1 / 2048;
        const discriminator = halfTie + tinyHalf;
        const smallest64 = 5e-324;
        const nan = 0/0;
        emit(new Uint8Array([
            Math.abs(-Infinity) === Infinity && 1 / Math.abs(-0) === Infinity,
            1 / Math.ceil(-0.2) === -Infinity && Math.ceil(1.1) === 2,
            1 / Math.floor(0.2) === Infinity && Math.floor(-1.1) === -2,
            Math.clz32() === 32 && Math.clz32(-1) === 0 && Math.clz32(9007199254740994) === 30,
            Math.imul(0xffffffff, 5) === -5 && Math.imul(-9007199254740994, 3) === -6
                && 1 / Math.imul() === Infinity,
            Math.fround(1 + 1 / 16777216) === 1 && 1 / Math.fround(-smallest64) === -Infinity,
            Math.f16round(halfTie) === 1 && Math.f16round.call(false, discriminator) === 1 + 1 / 1024,
            1 / Math.f16round(-tinyHalf) === -Infinity && 1 / Math.f16round(tinyHalf) === Infinity
                && Math.f16round(65520) === Infinity,
            Math.max() === -Infinity && 1 / Math.max(-0, 0) === Infinity && Math.max(3, 1, 9) === 9,
            Math.min() === Infinity && 1 / Math.min(0, -0) === -Infinity && Math.min(3, 1, 9) === 1,
            Math.round(0.49999999999999994) === 0 && 1 / Math.round(-0.5) === -Infinity
                && Math.round(-1.5) === -1,
            1 / Math.sign(-0) === -Infinity && Math.sign(Infinity) === 1 && Math.sign(-Infinity) === -1,
            Math.sqrt(smallest64) === 2.2227587494850775e-162 && 1 / Math.sqrt(-0) === -Infinity,
            Math.sqrt(-1) !== Math.sqrt(-1) && Math.sqrt(-Infinity) !== Math.sqrt(-Infinity),
            1 / Math.trunc(-0.2) === -Infinity && Math.trunc(1.8) === 1,
            Math.abs() !== Math.abs() && Math.sign(nan) !== Math.sign(nan),
            !('random' in Math) && typeof Math.random === 'undefined'
        ]));
        "#,
        17,
    );
}

#[test]
fn math_conversions_follow_get_method_and_observable_argument_order() {
    check(
        r#"
        let trace = '';
        const marker = {};
        const nullHint = {
            get [Symbol.toPrimitive]() { trace += 'n'; return null; },
            get valueOf() { trace += 'v'; return false; },
            toString() { trace += this === nullHint ? 's' : '!'; return '-4'; }
        };
        const undefinedHint = {
            get [Symbol.toPrimitive]() { trace += 'u'; return undefined; },
            valueOf() { trace += 'o'; return {}; },
            toString() { trace += 't'; return '0x10'; }
        };
        const success = {
            [Symbol.toPrimitive](hint) { trace += this === success && hint === 'number' ? 'p' : '!'; return 2; }
        };
        const late = { valueOf() { trace += 'L'; return 8; } };
        const calls = { [Symbol.toPrimitive]() { trace += 'c'; throw marker; } };
        const lookup = { get [Symbol.toPrimitive]() { trace += 'g'; throw marker; } };
        const bad = { [Symbol.toPrimitive]: 7, valueOf() { trace += '!'; return 1; } };
        const badNative = { [Symbol.toPrimitive]: Math, valueOf() { trace += '!'; return 1; } };
        const objectResult = { [Symbol.toPrimitive]() { trace += 'r'; return Math; }, valueOf() { trace += '!'; } };
        const symbolResult = { valueOf() { trace += 'y'; return Symbol.iterator; }, toString() { trace += '!'; } };
        const left = { valueOf() { trace += 'x'; return 3; } };
        const right = { valueOf() { trace += 'w'; return 4; } };
        const abs = Math.abs(nullHint, (trace += 'A', late));
        const floor = Math.floor(undefinedHint);
        const nan = Math.max(0/0, success, Infinity);
        let thrown = 0, types = 0;
        try { Math.min(0/0, success, lookup, late); } catch (e) { if (e === marker) thrown++; }
        try { Math.max(Infinity, success, calls, late); } catch (e) { if (e === marker) thrown++; }
        for (const argument of [bad, badNative, objectResult, symbolResult]) {
            try { Math.sign(argument); } catch (e) { if (e instanceof TypeError) types++; }
        }
        const product = Math.imul(left, right, (trace += 'I', late));
        try { Math((trace += 'C')); } catch (e) { if (e instanceof TypeError) types++; }
        try { new Math((trace += 'N')); } catch (e) { if (e instanceof TypeError) types++; }
        try { new Math.abs((trace += 'M')); } catch (e) { if (e instanceof TypeError) types++; }
        emit(new Uint8Array([
            abs === 4 && floor === 16 && nan !== nan && product === 12,
            thrown === 2 && types === 7,
            trace === 'AnvsuotppgpcryIxwCNM',
            Math.max('\uFEFF-0') === 0 && 1 / Math.max('\uFEFF-0') === -Infinity,
            Math.min('\uD800') !== Math.min('\uD800')
        ]));
        "#,
        5,
    );
}
