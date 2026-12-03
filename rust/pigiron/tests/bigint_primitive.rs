//! Independent strict Script witnesses for the native BigInt profile.
#![cfg(feature = "conformance-cli")]

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, Store, StoreGroup},
    vm::{
        create_bigint_primitive_compartment, create_string_code_units_compartment, evaluate,
        DeliveryProgress, Evaluation,
    },
};

const PROFILE: ScriptProfile = ScriptProfile::BigIntPrimitive46;
const LIMIT: u64 = 100_000_000;

fn install(group: &mut impl StoreGroup, profile: ScriptProfile, source: &str) {
    let artifact = compile_artifact_for_profile(source, profile)
        .unwrap_or_else(|error| panic!("compile {source}: {error:?}"));
    install_for_profile(group, 1, &artifact, profile).unwrap();
}

fn completed(group: &mut impl StoreGroup, source: &str) -> (u64, Value) {
    match evaluate(group, 1, source, LIMIT).unwrap() {
        (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(value))) => {
            (fuel.consumed, value)
        }
        other => panic!("evaluate {source}: {other:?}"),
    }
}

#[test]
fn bigint_exact_literals_sign_truth_and_property_names() {
    for source in [
        "0b1_001n === 0O1_1n && 0X0_9n === 9n &&
        9_007_199_254_740_993n === 0x20_0000_0000_0001n &&
        9007199254740993n !== 9007199254740992n;",
        r#"typeof -4n === "bigint" && !-0n && !!-4n && (0n ?? 1) === 0n &&
            -0n === 0x0n && -(-4n) === 4n && 4n !== 4 && 0n !== false &&
            0n !== null && 4n !== "4" && 4n !== {};"#,
        r#"let { 0x20_0000_0000_0001n: x } = { 9007199254740993n: 4 };
            class C { 0b100n() { return x; } }
            let obj = { [-4n]: 17 };
            new C()["4"]() === 4 && obj["-4"] === 17;"#,
        r#"let obj = {};
            Object.defineProperty(obj, 'key', { value: 0x20000000000001n });
            Object.defineProperty(obj, 'key', { value: 9007199254740993n });
            obj.key === 9007199254740993n &&
            new Set([0n, -0n, 4n, 4]).size === 3;"#,
    ] {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        create_bigint_primitive_compartment(&mut group, 1, &[]).unwrap();
        install(&mut group, PROFILE, source);
        assert_eq!(
            completed(&mut group, source).1,
            Value::Bool(true),
            "{source}"
        );
    }
}

#[test]
fn bigint_malformed_numeric_tokens_are_parse_errors() {
    for token in [
        "00n",
        "0_0n",
        "0b_1n",
        "0b2n",
        "0o8n",
        "0xGn",
        "1__2n",
        "1_n",
        "1.0n",
        "1e0n",
        "1N",
        "1nx",
        "1n2",
        r"1n\u0061",
        "1nπ",
    ] {
        let source = format!("{token};");
        let Err(error) = compile_artifact_for_profile(&source, PROFILE) else {
            panic!("accepted malformed BigInt token {token}");
        };
        let diagnostic = format!("{error:?}");
        assert!(diagnostic.contains("Syntax"), "{token}: {diagnostic}");
    }
    assert!(compile_artifact_for_profile("1n;", ScriptProfile::StringCodeUnits45).is_err());
}

#[test]
fn bigint_coercions_preserve_earlier_evaluation_and_catchable_type_errors() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_bigint_primitive_compartment(&mut group, 1, &[]).unwrap();
    let source = r#"
        const slice = String.prototype.slice;
        function typeError(fn) {
            try { fn(); } catch (e) { return e instanceof TypeError; }
            return false;
        }
        let order = "";
        const asBigInt = {
            [Symbol.toPrimitive](hint) { order += "B" + hint; return 4n; }
        };
        const asNumber = {
            [Symbol.toPrimitive](hint) { order += "N" + hint; return 1; }
        };
        const asString = {
            [Symbol.toPrimitive](hint) { order += "S" + hint; return "!"; }
        };
        let abrupt = false;
        try { 4n + { [Symbol.toPrimitive]() { throw 7; } }; }
        catch (e) { abrupt = e === 7; }
        const joined = asBigInt + asString;
        const ordered = typeError(() => asBigInt + asNumber);
        abrupt && joined === "4!" && ordered && order === "BdefaultSdefaultBdefaultNdefault"
            && slice.call(-9007199254740993n, 0, 5) === "-9007"
            && `value: ${-9007199254740993n}` === "value: -9007199254740993"
            && typeError(() => +4n)
            && typeError(() => String.fromCharCode({ valueOf() { return 4n; } }))
            && typeError(() => 4n >>> 1n)
            && 4n == 0x4n
            && typeError(() => Object.getOwnPropertyDescriptor(RegExp.prototype, "flags").get.call(4n))
            && typeError(() => Object.getOwnPropertyDescriptor(RegExp.prototype, "unicodeSets").get.call(4n));
    "#;
    install(&mut group, PROFILE, source);
    assert_eq!(completed(&mut group, source).1, Value::Bool(true));
}

#[test]
fn predecessor_only_script_has_identical_completion_and_fuel() {
    let source = r#"
        const m = new Map();
        m.set(7, "prior");
        let message = String.fromCharCode(65, 0xd800, 66).slice(0, 1);
        m.get(7) === "prior" && message === "A" && /a/.test("a");
    "#;
    let store45 = MemoryStore::new();
    let mut group45 = store45.begin(None).unwrap();
    create_string_code_units_compartment(&mut group45, 1, &[]).unwrap();
    install(&mut group45, ScriptProfile::StringCodeUnits45, source);
    let store46 = MemoryStore::new();
    let mut group46 = store46.begin(None).unwrap();
    create_bigint_primitive_compartment(&mut group46, 1, &[]).unwrap();
    install(&mut group46, PROFILE, source);
    let prior = completed(&mut group45, source);
    assert_eq!(prior.1, Value::Bool(true));
    assert_eq!(completed(&mut group46, source), prior);
}
