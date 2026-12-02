#![cfg(feature = "conformance-cli")]

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{
        Change, MemoryStore, NextHead, PointKey, Publication, Space, Store, StoreErrorKind,
        StoreGroup, BINDINGS_FORMAT,
    },
    vm::{
        admit_guest_compartment, create_bindings_compartment, evaluate, DeliveryProgress,
        Evaluation,
    },
};

const PROFILE: ScriptProfile = ScriptProfile::Bindings;
const BUDGET: u64 = 20_000;

fn install(group: &mut impl StoreGroup, source: &str) {
    let artifact = compile_artifact_for_profile(source, PROFILE)
        .unwrap_or_else(|error| panic!("compile {source}: {error:?}"));
    install_for_profile(group, 1, &artifact, PROFILE).unwrap();
}

fn assert_true(group: &mut impl StoreGroup, source: &str) {
    install(group, source);
    let result = evaluate(group, 1, source, BUDGET).unwrap().1;
    assert!(
        matches!(result, Some(Evaluation::Completed(Value::Bool(true)))),
        "{source}: {result:?}"
    );
}

#[test]
fn guest_construction_and_borrowed_members_preserve_authority() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_bindings_compartment(&mut group, 1, &[]).unwrap();
    assert_true(
        &mut group,
        r#"
        function throwsTypeError(f) {
            try { f(); } catch (error) { return error instanceof TypeError; }
            return false;
        }
        var shared = {};
        var bag = Object.create(null);
        Object.defineProperty(bag, 'shared', { value: shared });
        Object.defineProperty(bag, 'toString', { value: 17 });
        var child = new Compartment(bag);
        var target = child.globalThis;
        var C = target.Compartment;
        var sibling = new C(undefined);
        var proto = Compartment.prototype;
        var getGlobal = Object.getOwnPropertyDescriptor(proto, 'globalThis').get;
        var copied = Object.getOwnPropertyDescriptor(target, 'shared');
        var ctorPrototype = Object.getOwnPropertyDescriptor(C, 'prototype');
        var fake = Object.create(proto);
        var touched = 0;
        var badBag = {};
        Object.defineProperty(badBag, 'mine', { get: function () { touched += 1; } });
        var symbolBag = {};
        symbolBag[Symbol.iterator] = 2;
        var disguised = { toString: function () { touched += 1; return '1;'; } };
        var noGrant = false;
        try { child.evaluate('1;'); } catch (e) { noGrant = e instanceof SyntaxError; }
        noGrant && child instanceof C && sibling instanceof Compartment
            && C !== Compartment && C === target.Compartment
            && C !== sibling.globalThis.Compartment
            && C.prototype === proto && Object.getPrototypeOf(C) === Object.getPrototypeOf(Object)
            && C.length === 0 && C.name === 'Compartment' && Object.isFrozen(C)
            && ctorPrototype.value === proto
            && !ctorPrototype.writable && !ctorPrototype.enumerable && !ctorPrototype.configurable
            && Object.getOwnPropertyDescriptor(proto, 'constructor') === undefined
            && getGlobal.call(child) === target
            && target !== globalThis && target !== sibling.globalThis && target.globalThis === target
            && target.Object === Object && target.Map === Map && target.toString === 17
            && copied.value === shared && copied.writable && copied.enumerable && copied.configurable
            && !('shared' in sibling.globalThis)
            && throwsTypeError(function () { C(); })
            && throwsTypeError(function () { new C({}, undefined); })
            && throwsTypeError(function () { new C(badBag); })
            && throwsTypeError(function () { new C(symbolBag); })
            && throwsTypeError(function () { new C({'eval': 1}); })
            && throwsTypeError(function () { new C({'var': 1}); })
            && throwsTypeError(function () { new C(Object.create({})); })
            && throwsTypeError(function () { getGlobal.call(fake); })
            && throwsTypeError(function () { child.evaluate.call(fake, '1;'); })
            && throwsTypeError(function () { child.evaluate(disguised); })
            && throwsTypeError(function () { child.evaluate('1;', undefined); })
            && touched === 0;
        "#,
    );
}

#[test]
fn nested_script_uses_its_own_globals_and_rolls_back_with_the_delivery() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_bindings_compartment(&mut group, 1, &[]).unwrap();
    assert_true(
        &mut group,
        "var log = [], token = {}, settle;
         var gate = new Promise(function (resolve) { settle = resolve; });
         var child = new Compartment({ log: log, token: token, gate: gate });
         var sibling = new Compartment();
         var outer = 40;
        var read, fresh; child.globalThis !== globalThis;",
    );
    let throwing = "globalThis.record = this; throw token;\r\n";
    let nested = "let inside = 2;\r\n(new Promise(function (resolve) { resolve(0); })).then(\
        function () { log[log.length] = inside; });\r\n\
        (async function () { let value = await gate; log[log.length] = value + inside; })();\r\n\
        (function () { return inside; });";
    for source in [throwing, nested] {
        let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
        admit_guest_compartment(&mut group, 1, "child", &artifact).unwrap();
    }
    let publication = group.commit(
        NextHead {
            revision: "granted".into(),
            format_version: BINDINGS_FORMAT.into(),
            consumer: Vec::new(),
        },
        &[],
    );
    assert!(matches!(publication, Publication::Committed(_)));
    let mut group = store.begin(Some("granted")).unwrap();
    let source = r#"
        (new Promise(function (resolve) { resolve(0); })).then(
            function () { log[log.length] = outer; });
        var evaluateOther = Compartment.prototype.evaluate;
        var wrongSource = false, wrongTarget = false, rightThrow = false;
        try { child.evaluate('globalThis.record = this; throw token;\n'); }
        catch (e) { wrongSource = e instanceof SyntaxError; }
        try { sibling.evaluate('globalThis.record = this; throw token;\r\n'); }
        catch (e) { wrongTarget = e instanceof SyntaxError; }
        try { evaluateOther.call(child, 'globalThis.record = this; throw token;\r\n'); }
        catch (e) { rightThrow = e === token; }
        fresh = new Compartment();
        read = child.evaluate('let inside = 2;\r\n(new Promise(function (resolve) { resolve(0); })).then(function () { log[log.length] = inside; });\r\n(async function () { let value = await gate; log[log.length] = value + inside; })();\r\n(function () { return inside; });');
        (new Promise(function (resolve) { resolve(0); })).then(
            function () { log[log.length] = outer + 2; });
        wrongSource && wrongTarget && rightThrow && log.length === 0 && outer === 40
            && child.globalThis.record === child.globalThis
            && !('record' in globalThis) && !('inside' in child.globalThis) && read() === 2;
    "#;
    install(&mut group, source);
    let (progress, result) = evaluate(&mut group, 1, source, BUDGET).unwrap();
    assert!(
        matches!(result, Some(Evaluation::Completed(Value::Bool(true)))),
        "{result:?}"
    );
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("{progress:?}");
    };
    let check = "log.length === 3 && log[0] === 40 && log[1] === 2 && log[2] === 42
        && read() === 2 && fresh instanceof Compartment;";
    assert_true(&mut group, check);
    drop(group);
    let mut retry = store.begin(Some("granted")).unwrap();
    assert_true(&mut retry, "globalThis.sealed = 42; true;");
    install(&mut retry, source);
    let (progress, value) = evaluate(&mut retry, 1, source, fuel.consumed - 1).unwrap();
    assert!(matches!(progress, DeliveryProgress::FuelExhausted { .. }));
    assert!(value.is_none());
    assert_true(
        &mut retry,
        "sealed === 42 && log.length === 0 && read === undefined && fresh === undefined
            && !('record' in child.globalThis);",
    );
    let (progress, value) = evaluate(&mut retry, 1, source, fuel.consumed).unwrap();
    assert!(matches!(
        progress,
        DeliveryProgress::Quiescent { fuel: retry } if retry.consumed == fuel.consumed
    ));
    assert!(matches!(
        value,
        Some(Evaluation::Completed(Value::Bool(true)))
    ));
    assert_true(&mut retry, check);
    let publication = retry.commit(
        NextHead {
            revision: "pending".into(),
            format_version: BINDINGS_FORMAT.into(),
            consumer: Vec::new(),
        },
        &[],
    );
    assert!(matches!(publication, Publication::Committed(_)));
    let mut group = store.begin(Some("pending")).unwrap();
    assert_true(&mut group, "settle(7); log.length === 3;");
    assert_true(&mut group, "log.length === 4 && log[3] === 9;");
}

#[test]
fn corrupt_granted_code_aborts_nested_evaluation_outside_guest_completions() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_bindings_compartment(&mut group, 1, &[]).unwrap();
    assert_true(&mut group, "var child = new Compartment(); true;");
    let artifact = compile_artifact_for_profile("globalThis.executed = true;", PROFILE).unwrap();
    admit_guest_compartment(&mut group, 1, "child", &artifact).unwrap();
    let key = PointKey {
        space: Space::Code,
        key: artifact.identity().to_vec(),
    };
    let source = "try { child.evaluate('globalThis.executed = true;'); }
                  catch (e) { globalThis.caught = true; }";
    install(&mut group, source);
    let mut bytes = artifact.bytes().to_vec();
    *bytes.last_mut().unwrap() ^= 1;
    group.stage_group(&[Change::Put(key, bytes)]).unwrap();
    let failure = evaluate(&mut group, 1, source, BUDGET).unwrap_err();
    assert_eq!(failure.kind, StoreErrorKind::Corrupt);
}
