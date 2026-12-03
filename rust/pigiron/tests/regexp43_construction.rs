//! Native profile 43 RegExp construction and inherited property behavior.
#![cfg(feature = "conformance-cli")]

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, Store},
    vm::{create_regexp_compartment, evaluate, DeliveryProgress, Evaluation, GuestError},
};

fn evaluate_source(source: &str, budget: u64) -> (DeliveryProgress, Option<Evaluation>) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    let profile = ScriptProfile::RegExp43;
    create_regexp_compartment(&mut group, 1, &[]).unwrap();
    let artifact = compile_artifact_for_profile(source, profile).unwrap();
    install_for_profile(&mut group, 1, &artifact, profile).unwrap();
    evaluate(&mut group, 1, source, budget).unwrap()
}

fn passes(source: &str) {
    let (progress, evaluation) = evaluate_source(source, 100_000);
    assert!(matches!(progress, DeliveryProgress::Quiescent { .. }));
    assert!(
        matches!(evaluation, Some(Evaluation::Completed(Value::Bool(true)))),
        "guest result: {evaluation:?}"
    );
}

#[test]
fn construction_preserves_original_slots_and_ordinary_last_index() {
    passes(
        r#"
        const first = RegExp('a', 'ig');
        const same = RegExp(first);
        first[Symbol.match] = false;
        const copy = RegExp(first);
        const constructed = new RegExp(first, 'm');
        const desc = Object.getOwnPropertyDescriptor(first, 'lastIndex');
        const source = Object.getOwnPropertyDescriptor(RegExp.prototype, 'source').get;
        first.lastIndex = 3;
        Object.setPrototypeOf(first, null);
        Object.freeze(first);
        same === first && copy !== first && copy.flags === 'gi' &&
        constructed.source === 'a' && constructed.flags === 'm' &&
        desc.value === 0 && 1 / desc.value === Infinity &&
        desc.writable && !desc.configurable && !desc.enumerable &&
        first.lastIndex === 3 && source.call(first) === 'a' &&
        Object.prototype.toString.call(first) === '[object RegExp]' &&
        Object.prototype.toString.call(RegExp.prototype) === '[object Object]' &&
        RegExp[Symbol.species] === RegExp;
        "#,
    );
}

#[test]
fn observable_gets_and_string_conversion_follow_constructor_order() {
    passes(
        r#"
        let order = '';
        const pattern = {
            get [Symbol.match]() { order += 'm'; return true; },
            get constructor() { order += 'c'; return null; },
            get source() {
                order += 's';
                return {
                    [Symbol.toPrimitive](hint) {
                        order += hint === 'string' ? 'p' : '?';
                        return 'a';
                    }
                };
            },
            get flags() {
                order += 'f';
                return {
                    toString() { order += 't'; return 'y'; },
                    valueOf() { order += '?'; return 'g'; }
                };
            }
        };
        const call = RegExp(pattern);
        const constructed = new RegExp(pattern, 'i');
        order === 'mcsfptmsp' && call.toString() === '/a/y' &&
        constructed.toString() === '/a/i';
        "#,
    );
}

#[test]
fn generic_descriptors_observe_shadowing_and_prototype_exceptions() {
    passes(
        r#"
        const proto = RegExp.prototype;
        const flags = Object.getOwnPropertyDescriptor(proto, 'flags').get;
        const flag = Object.getOwnPropertyDescriptor(proto, 'global').get;
        let order = '';
        const generic = {
            get hasIndices() { order += 'd'; return 1; },
            get global() { order += 'g'; return 0; },
            get ignoreCase() { order += 'i'; return {}; },
            get multiline() { order += 'm'; return ''; },
            get dotAll() { order += 's'; return false; },
            get unicode() { order += 'u'; return true; },
            get unicodeSets() { order += 'v'; return 'yes'; },
            get sticky() { order += 'y'; return null; }
        };
        const projected = flags.call(generic);
        const text = proto.toString.call({
            get source() { order += 'S'; return {toString() { order += 'A'; return 'x'; }}; },
            get flags() { order += 'F'; return {toString() { order += 'B'; return 'g'; }}; }
        });
        let throws = 0;
        try { flag.call({}); } catch (e) { throws += e instanceof TypeError ? 1 : 0; }
        try { flags.call(0); } catch (e) { throws += e instanceof TypeError ? 1 : 0; }
        try { proto.toString.call({source: Symbol(), flags: ''}); }
        catch (e) { throws += e instanceof TypeError ? 1 : 0; }
        order === 'dgimsuvySAFB' && projected === 'diuv' && text === '/x/g' &&
        proto.source === '(?:)' && proto.flags === '' && proto.global === undefined &&
        flag.call(RegExp('a', 'g')) === true && RegExp('a').unicodeSets === false && throws === 3;
        "#,
    );
}

#[test]
fn construction_uses_actual_new_target_prototype() {
    passes(
        r#"
        class Derived extends RegExp {}
        function Other() {}
        const derived = new Derived('abc');
        const previous = Other.prototype;
        const reflect = Reflect.construct(RegExp, ['def'], Other);
        const source = Object.getOwnPropertyDescriptor(RegExp.prototype, 'source').get;
        const bound = new (RegExp.bind(null, 'ghi'))();
        Other.prototype = 1;
        const fallback = Reflect.construct(RegExp, ['jkl'], Other);
        Object.getPrototypeOf(derived) === Derived.prototype &&
        Object.getPrototypeOf(reflect) === previous &&
        source.call(reflect) === 'def' && derived.source === 'abc' &&
        bound.source === 'ghi' && Object.getPrototypeOf(fallback) === RegExp.prototype;
        "#,
    );
}

#[test]
fn source_escaping_keeps_utf16_and_lexical_spelling() {
    passes(
        r#"
        RegExp('').source === '(?:)' &&
        RegExp('[/]/').source === '[/]\\/' &&
        RegExp('\\/').source === '\\/' &&
        RegExp('\n\r\u2028\u2029').source === '\\n\\r\\u2028\\u2029' &&
        RegExp('\\' + '\n').source === '\\n' &&
        RegExp('\uD800').source === '\uD800';
        "#,
    );
}

#[test]
fn syntax_failures_allow_catch_and_preserve_reentrant_effects() {
    passes(
        r#"
        let nested;
        let caught = false;
        const source = {toString() { nested = RegExp('k', 'g'); return '['; }};
        try { new RegExp(source); }
        catch (e) { caught = e instanceof SyntaxError; }
        caught && nested.toString() === '/k/g';
        "#,
    );
    let (_, result) = evaluate_source("try { RegExp('(a)\\\\1'); } catch (_) { true; }", 100_000);
    assert!(matches!(
        result,
        Some(Evaluation::Abrupt(GuestError::Unsupported))
    ));
}

#[test]
fn construction_and_source_projection_have_a_deterministic_fuel_boundary() {
    let source = r#"RegExp('[/]/', 'ig').source === '[/]\\/';"#;
    let (progress, _) = evaluate_source(source, 100_000);
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("expected a quiescent run")
    };
    let (progress, result) = evaluate_source(source, fuel.consumed);
    assert!(matches!(progress, DeliveryProgress::Quiescent { .. }));
    assert!(matches!(
        result,
        Some(Evaluation::Completed(Value::Bool(true)))
    ));
    let (progress, result) = evaluate_source(source, fuel.consumed - 1);
    assert!(matches!(progress, DeliveryProgress::FuelExhausted { .. }));
    assert!(result.is_none());
}

#[test]
fn generic_flags_debits_each_inherited_lookup() {
    const READ: &str = "readFlags.call(target);";
    let cost = |receiver| {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        let profile = ScriptProfile::RegExp43;
        create_regexp_compartment(&mut group, 1, &[]).unwrap();
        let setup = format!("globalThis.readFlags = Object.getOwnPropertyDescriptor(RegExp.prototype, 'flags').get; globalThis.target = {receiver};");
        for source in [setup.as_str(), READ] {
            let artifact = compile_artifact_for_profile(source, profile).unwrap();
            install_for_profile(&mut group, 1, &artifact, profile).unwrap();
        }
        let (_, setup_result) = evaluate(&mut group, 1, &setup, 100_000).unwrap();
        assert!(matches!(setup_result, Some(Evaluation::Completed(_))));
        let (progress, result) = evaluate(&mut group, 1, READ, 100_000).unwrap();
        assert!(
            matches!(result, Some(Evaluation::Completed(Value::String(units))) if units.is_empty())
        );
        let DeliveryProgress::Quiescent { fuel } = progress else {
            panic!("flags getter did not quiesce")
        };
        fuel.consumed
    };
    assert_eq!(cost("Object.create({})"), cost("{}") + 8);
}
