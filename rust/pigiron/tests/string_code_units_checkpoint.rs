//! Native String code-unit reflection, checkpoint admission, and transfer.
#![cfg(all(
    feature = "browser-cli",
    feature = "conformance-cli",
    feature = "native-sqlite",
    not(target_arch = "wasm32")
))]

use std::{env, fs, num::NonZeroU128, path::Path, process::Command};

use pigiron::{
    heap::{ObjectId, Value},
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{transfer::LogicalCheckpoint, NextHead, Publication, StoreErrorKind, StoreGroup},
    vm::{
        create_regexp_compartment, create_regexp_lookahead_compartment,
        create_string_code_units_compartment, evaluate, initialize_consumer_for_profile,
        open_consumer, recover_resolver, retain_resolver, run_delivery, run_resolver_delivery,
        DeliveryProgress, Endowment, Evaluation, Lineage, Origin, PinEntropy, Scalar,
        STRING_CODE_UNITS_CONSUMER_INVOKE_SCHEDULE,
    },
};
use rusqlite::{params, Connection};
use serde_json::{json, Value as Json};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

#[allow(dead_code)]
#[path = "support/checkpoint_points.rs"]
mod checkpoint_points;

const PROFILE: ScriptProfile = ScriptProfile::StringCodeUnits45;
const LINEAGE: Lineage = Lineage::new([45; 32]);
const LINEAGE_HEX: &str = "2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d2d";

const BUDGET: u64 = 1_000_000;
const FROM_CHAR_CODE: &[u8] = b"\x07\x11String.fromCharCode";
const SLICE: &[u8] = b"\x07\x11String.prototype.slice";
const REGEXP: &[u8] = b"\x07\x11RegExp";

const VERIFY: &str = r#"
    (function () {
    function locked(o, k, value) {
        const d = Object.getOwnPropertyDescriptor(o, k);
        return d !== undefined && d.value === value &&
            !d.writable && !d.enumerable && !d.configurable &&
            !('get' in d) && !('set' in d);
    }
    function typeError(f) {
        try { f(); } catch (e) { return e instanceof TypeError; }
        return false;
    }
    function shape(g) {
        const s = g.String, p = s.prototype, a = s.fromCharCode, b = p.slice;
        const ks = Reflect.ownKeys(p), fp = Object.getPrototypeOf(function () {});
        return Reflect.ownKeys(s).join(',') === 'length,name,prototype,fromCharCode' &&
            ks.length === 6 && ks[0] === 'length' && ks[1] === 'constructor' &&
            ks[2] === 'slice' && ks[3] === 'toString' && ks[4] === 'valueOf' &&
            ks[5] === Symbol.iterator && locked(p, Symbol.iterator, ''[Symbol.iterator]) &&
            locked(s, 'fromCharCode', a) && locked(p, 'slice', b) &&
            Reflect.ownKeys(a).join(',') === 'length,name' &&
            Reflect.ownKeys(b).join(',') === 'length,name' &&
            locked(a, 'length', 1) && locked(a, 'name', 'fromCharCode') &&
            locked(b, 'length', 2) && locked(b, 'name', 'slice') &&
            Object.getPrototypeOf(a) === fp && Object.getPrototypeOf(b) === fp &&
            !Object.isExtensible(a) && !Object.isExtensible(b) &&
            Object.getOwnPropertyDescriptor(a, 'call') === undefined &&
            Object.getOwnPropertyDescriptor(b, 'call') === undefined &&
            a.call === fp.call && b.call === fp.call &&
            a.constructor === fp.constructor && b.constructor === fp.constructor;
    }
    const child = branch.globalThis, fp = Object.getPrototypeOf(function () {});
    const source = Object.getOwnPropertyDescriptor(RegExp.prototype, 'source');
    const regexp = new RegExp('manifest');

    let denied = false;
    try { branch.evaluate('globalThis.escalated = true'); }
    catch (e) { denied = e instanceof SyntaxError; }
    return shape(globalThis) && shape(child) &&
        typeof source.get === 'function' && source.set === undefined &&
        !source.enumerable && !source.configurable &&
        regexp.source === 'manifest' && source.get.call(regexp) === 'manifest' &&
        savedFrom === String.fromCharCode && savedSlice === String.prototype.slice &&
        savedFrom === child.String.fromCharCode && savedSlice === child.String.prototype.slice &&
        savedCall() === '\uD800' && savedFrom !== savedSlice && harden(savedFrom) === savedFrom &&
        harden(savedSlice) === savedSlice &&
        savedFrom.call(null, 65, 0xd800, 66) === 'A\uD800B' &&
        savedSlice.call('A\uD800B', 1, 2) === '\uD800' &&
        typeError(() => new savedFrom()) && typeError(() => new savedSlice()) &&
        typeError(() => Reflect.construct(savedFrom, [], Object)) &&
        typeError(() => Reflect.construct(savedSlice, [], Object)) &&
        typeError(() => fp.constructor('return globalThis')) &&
        typeError(() => new fp.constructor('return globalThis')) &&
        denied && child.out === undefined && child.escalated === undefined;
    })();
"#;
const SEED: &str = r#"
    globalThis.savedFrom = String.fromCharCode;
    globalThis.savedSlice = String.prototype.slice;
    globalThis.savedCall = (function (from, slice) {
        return function () { return slice.call(from(65, 0xd800, 66), 1, 2); };
    })(savedFrom, savedSlice);
    globalThis.branch = new Compartment({slice: 1, fromCharCode: 2});
    function blocked(key) {
        const endowments = {};
        endowments[key] = 42;
        try { new Compartment(endowments); } catch (e) { return e instanceof TypeError; }
        return false;
    }
    blocked('String') && blocked('RegExp') && blocked('eval') &&
        branch.globalThis.slice === 1 && branch.globalThis.fromCharCode === 2;
"#;
const PRIOR_SEED: &str = r#"
    globalThis.regexpAlias = RegExp;
    !Object.getOwnPropertyDescriptor(String, 'fromCharCode') &&
        !Object.getOwnPropertyDescriptor(String.prototype, 'slice');
"#;

fn install(group: &mut impl StoreGroup, profile: ScriptProfile, source: &str) {
    let artifact = compile_artifact_for_profile(source, profile).unwrap();
    install_for_profile(group, 1, &artifact, profile).unwrap();
}

fn check(group: &mut impl StoreGroup, profile: ScriptProfile, source: &str) {
    let result = evaluate(group, 1, source, BUDGET).unwrap();
    assert!(
        matches!(result, (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(Value::Bool(true)))) if fuel.schedule == profile.schedule()),
        "{result:?}"
    );
}

fn publish(group: impl StoreGroup, revision: &str) {
    let format_version = group.checkpoint_format().to_owned();
    let result = group.commit(
        NextHead {
            revision: revision.into(),
            format_version,
            consumer: vec![],
        },
        &[],
    );
    assert!(matches!(result, Publication::Committed(_)), "{result:?}");
}

fn seed(store: &SqliteStore, profile: ScriptProfile, formats: &str) {
    let mut group = store.begin(None).unwrap();
    initialize_consumer_for_profile(&mut group, LINEAGE, profile).unwrap();
    let endowments = [Endowment {
        name: "out".into(),
        tag: 1,
    }];
    match profile {
        ScriptProfile::RegExp43 => create_regexp_compartment(&mut group, 1, &endowments),
        ScriptProfile::RegExpLookahead44 => {
            create_regexp_lookahead_compartment(&mut group, 1, &endowments)
        }
        PROFILE => create_string_code_units_compartment(&mut group, 1, &endowments),
        _ => unreachable!(),
    }
    .unwrap();
    assert_eq!(group.checkpoint_format(), formats);
    let (seed, verify) = if profile == PROFILE {
        (SEED, VERIFY)
    } else {
        (PRIOR_SEED, "regexpAlias === RegExp")
    };
    for script in [seed, verify, "globalThis.regexpAlias"] {
        install(&mut group, profile, script);
    }
    check(&mut group, profile, seed);
    check(&mut group, profile, verify);
    publish(group, "seed");
}

fn verify(store: &SqliteStore, profile: ScriptProfile, source: &str) {
    let head = store.snapshot().unwrap().unwrap();
    let mut group = open_consumer(store, &head, LINEAGE).unwrap();
    check(&mut group, profile, source);
    group.discard().unwrap();
}

fn image(store: &SqliteStore) -> Json {
    store.export_transfer(LINEAGE_HEX).unwrap().to_json()
}

fn assert_image(store: &SqliteStore, expected: &Json) {
    let actual = image(store);
    for field in ["head", "lineage", "batches", "history"] {
        assert_eq!(actual[field], expected[field], "{field}");
    }
    let points = |image: &Json| {
        image["points"]
            .as_array()
            .unwrap()
            .iter()
            .map(|point| (point[0].to_string(), point[1].clone()))
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    let left = points(&actual);
    let right = points(expected);
    for key in left.keys().chain(right.keys()) {
        assert!(left.get(key) == right.get(key), "point {key} differs");
    }
}

fn alias_point(image: &Json, alias: &str, expected: &[u8]) -> usize {
    let suffix: Vec<_> = alias.encode_utf16().flat_map(u16::to_be_bytes).collect();
    image["points"]
        .as_array()
        .unwrap()
        .iter()
        .position(|point| {
            let key: Vec<u8> = serde_json::from_value(point[0][1].clone()).unwrap();
            let value: Vec<u8> = serde_json::from_value(point[1].clone()).unwrap();
            point[0][0] == 1 && key.ends_with(&suffix) && value.ends_with(expected)
        })
        .unwrap_or_else(|| panic!("missing {alias} alias"))
}

fn replace_suffix(mut value: Vec<u8>, expected: &[u8], replacement: &[u8]) -> Vec<u8> {
    assert!(value.ends_with(expected));
    value.truncate(value.len() - expected.len());
    value.extend_from_slice(replacement);
    value
}

#[test]
#[ignore = "fresh process entry for native String45 checkpoint transfer"]
fn string45_checkpoint_child() {
    let store = SqliteStore::open(env::var_os("PIGIRON_STRING45_DB").unwrap()).unwrap();
    let file = env::var_os("PIGIRON_STRING45_IMAGE").unwrap();
    let expected: Json = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
    let mode = env::var("PIGIRON_STRING45_MODE").unwrap();
    if store.snapshot().unwrap().is_none() {
        let checkpoint = LogicalCheckpoint::from_json(&expected, LINEAGE_HEX).unwrap();
        store.import_transfer(&checkpoint, LINEAGE_HEX).unwrap();
    }
    match mode.as_str() {
        "reflection" => verify(&store, PROFILE, VERIFY),
        "refund" | "exact" => {
            let budget = env::var("PIGIRON_STRING45_FUEL").unwrap().parse().unwrap();
            let exact = (mode == "exact").then_some(budget);
            assert_eq!(replay(&store, budget, exact.is_none()), exact);
            if exact.is_some() {
                return;
            }
        }
        _ => panic!("unknown child mode {mode}"),
    }
    assert_image(&store, &expected);
}

fn child(db: &Path, image: &Path, mode: &str, budget: u64) {
    let output = Command::new(env::current_exe().unwrap())
        .args(["--exact", "string45_checkpoint_child", "--ignored"])
        .env("PIGIRON_STRING45_DB", db)
        .env("PIGIRON_STRING45_IMAGE", image)
        .env("PIGIRON_STRING45_MODE", mode)
        .env("PIGIRON_STRING45_FUEL", budget.to_string())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn locked_metadata_and_aliases_survive_reopen_and_typed_transfer() {
    let source = cold::Fixture::new();
    let store = SqliteStore::open(source.path()).unwrap();
    seed(&store, PROFILE, "45+consumer-invoke-1");
    let exported = image(&store);
    alias_point(&exported, "savedFrom", FROM_CHAR_CODE);
    alias_point(&exported, "savedSlice", SLICE);
    drop(store);

    let file = source.path().with_extension("json");
    fs::write(&file, serde_json::to_vec(&exported).unwrap()).unwrap();
    child(&source.path(), &file, "reflection", 0);
    let destination = cold::Fixture::new();
    child(&destination.path(), &file, "reflection", 0);
}

#[test]
fn predecessor_tuples_admit_legacy_records_and_reject_string45_references() {
    let current = cold::Fixture::new();
    let current_store = SqliteStore::open(current.path()).unwrap();
    seed(&current_store, PROFILE, "45+consumer-invoke-1");

    for (profile, format) in [
        (ScriptProfile::RegExp43, "43+consumer-invoke-1"),
        (ScriptProfile::RegExpLookahead44, "44+consumer-invoke-1"),
    ] {
        let source = cold::Fixture::new();
        let store = SqliteStore::open(source.path()).unwrap();
        seed(&store, profile, format);
        let exported = image(&store);
        let destination = cold::Fixture::new();
        let dest = SqliteStore::open(destination.path()).unwrap();
        let checkpoint = LogicalCheckpoint::from_json(&exported, LINEAGE_HEX).unwrap();
        dest.import_transfer(&checkpoint, LINEAGE_HEX).unwrap();
        verify(&dest, profile, "regexpAlias === RegExp");
        assert_image(&dest, &exported);

        let mut wrong_tuple = image(&current_store);
        wrong_tuple["head"]["formatVersion"] = json!(format);
        for entry in wrong_tuple["history"].as_array_mut().unwrap() {
            entry["head"]["formatVersion"] = json!(format);
        }
        assert!(LogicalCheckpoint::from_json(&wrong_tuple, LINEAGE_HEX).is_err());

        let index = alias_point(&exported, "regexpAlias", REGEXP);
        let key: Vec<u8> = serde_json::from_value(exported["points"][index][0][1].clone()).unwrap();
        let original: Vec<u8> =
            serde_json::from_value(exported["points"][index][1].clone()).unwrap();
        let head = store.snapshot().unwrap().unwrap();
        drop(store);
        for reference in [FROM_CHAR_CODE, SLICE] {
            let value = replace_suffix(original.clone(), REGEXP, reference);
            let mut forged = exported.clone();
            forged["points"][index][1] = json!(value);
            assert!(matches!(
                LogicalCheckpoint::from_json(&forged, LINEAGE_HEX),
                Err(error) if error.kind == StoreErrorKind::Corrupt
            ));

            let conn = Connection::open(source.path()).unwrap();
            assert_eq!(
                conn.execute(
                    "UPDATE pigiron_record SET value = ?1 WHERE space = 1 AND key = ?2",
                    params![value, &key],
                )
                .unwrap(),
                1
            );
            drop(conn);
            // The property is outside the bounded cold-open checks.
            let reopened = SqliteStore::open(source.path()).unwrap();
            let mut group = open_consumer(&reopened, &head, LINEAGE).unwrap();
            let result = evaluate(&mut group, 1, "globalThis.regexpAlias", BUDGET);
            assert!(
                matches!(&result, Err(error) if error.kind == StoreErrorKind::Corrupt),
                "{result:?}"
            );
            drop(group);
            assert_eq!(reopened.snapshot().unwrap(), Some(head.clone()));
        }
    }
}

#[test]
fn opening_an_enrolled_checkpoint_is_independent_of_unrelated_heap_inventory() {
    let fixture = cold::Fixture::new();
    let path = fixture.path();
    let store = SqliteStore::open(&path).unwrap();
    seed(&store, PROFILE, "45+consumer-invoke-1");
    drop(store);
    let open = || {
        let store = SqliteStore::open(&path).unwrap();
        let head = store.snapshot().unwrap().unwrap();
        open_consumer(&store, &head, LINEAGE)
            .unwrap()
            .discard()
            .unwrap();
        let work = store.work();
        assert_eq!(work.fullscan_steps, 0, "{work:?}");
        assert_eq!(work.written_records, 0, "{work:?}");
        work
    };
    let small = open();
    let graph = ObjectId::from_bytes(9_999_u64.to_be_bytes());
    cold::populate_graph(&path, graph, 10_000);
    assert_eq!(open(), small);
}

const ORIGIN: Origin = Origin::new(LINEAGE, 1);
const REPLAY_SEED: &str = r#"
    var reply;
    const gate = new Promise(resolve => { reply = resolve; });
    const from = String.fromCharCode;
    const slice = String.prototype.slice;
    var trace = '';
    var answer = '';
    const first = { valueOf() {
        trace += 'F';
        out(new Uint8Array([70]));
        return 0xd800;
    } };
    const start = { valueOf() {
        trace += 'S';
        out(new Uint8Array([83]));
        return 1;
    } };
    async function resume() {
        const value = await gate;
        out(new Uint8Array([value]));
        if (from !== String.fromCharCode || slice !== String.prototype.slice) throw 1;
        answer = slice.call(from(65, first, 66), start, 2);
        if (answer !== '\uD800' || trace !== 'FS') throw 2;
        out(new Uint8Array([answer.length]));
    }
    resume();
"#;
const REPLAY_VERIFY: &str = "trace === 'FS' && answer === '\\uD800'";

fn park(store: &SqliteStore) {
    let mut group = store.begin(None).unwrap();
    initialize_consumer_for_profile(&mut group, LINEAGE, PROFILE).unwrap();
    create_string_code_units_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: 1,
        }],
    )
    .unwrap();
    for script in [REPLAY_SEED, REPLAY_VERIFY, "reply = undefined;"] {
        install(&mut group, PROFILE, script);
    }
    assert!(matches!(
        run_delivery(&mut group, 1, REPLAY_SEED, BUDGET).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    let pin = retain_resolver(
        &mut group,
        ORIGIN,
        &"reply".encode_utf16().collect::<Vec<_>>(),
        PinEntropy::new([45; 16]),
        "parked",
    )
    .unwrap()
    .unwrap();
    assert_eq!(pin.serial().get(), 1);
    assert!(matches!(
        run_delivery(&mut group, 1, "reply = undefined;", BUDGET).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    publish(group, "parked");
}

fn replay(store: &SqliteStore, budget: u64, short: bool) -> Option<u64> {
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(head.revision, "parked");
    let serial = NonZeroU128::new(1).unwrap();
    let pin = recover_resolver(store, &head, ORIGIN, serial)
        .unwrap()
        .unwrap();
    let argument = Scalar::NumberBits(42.0_f64.to_bits());
    let mut group = open_consumer(store, &head, LINEAGE).unwrap();
    let progress = run_resolver_delivery(&mut group, ORIGIN, &pin, argument, budget).unwrap();
    if short {
        let DeliveryProgress::FuelExhausted { fuel } = progress else {
            panic!("delivery should exhaust {budget} credits: {progress:?}");
        };
        assert_eq!(fuel.schedule, STRING_CODE_UNITS_CONSUMER_INVOKE_SCHEDULE);
        group.discard().unwrap();
        assert_eq!(store.snapshot().unwrap(), Some(head.clone()));
        assert!(store.batch(&head, "reply").unwrap().is_none());
        assert!(recover_resolver(store, &head, ORIGIN, serial).unwrap() == Some(pin));
        return None;
    }

    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("delivery should succeed at {budget} credits: {progress:?}");
    };
    assert_eq!(fuel.schedule, STRING_CODE_UNITS_CONSUMER_INVOKE_SCHEDULE);
    publish(group, "reply");
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, "reply").unwrap().unwrap();
    assert_eq!(batch.len(), 4);
    for (ordinal, (record, expected)) in batch.iter().zip([42, 70, 83, 1]).enumerate() {
        assert_eq!(
            (record.revision.as_str(), record.ordinal, record.tag),
            ("reply", ordinal as u64, 1)
        );
        assert_eq!(record.payload, [expected]);
    }
    verify(store, PROFILE, REPLAY_VERIFY);

    let mut group = open_consumer(store, &head, LINEAGE).unwrap();
    assert!(matches!(
        run_resolver_delivery(&mut group, ORIGIN, &pin, argument, BUDGET).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    publish(group, "duplicate");
    let head = store.snapshot().unwrap().unwrap();
    assert!(store.batch(&head, "duplicate").unwrap().is_none());
    verify(store, PROFILE, REPLAY_VERIFY);
    Some(fuel.consumed)
}

#[test]
fn metered_hooks_roll_back_and_replay_exactly_after_cold_transfer() {
    let source = cold::Fixture::new();
    let store = SqliteStore::open(source.path()).unwrap();
    park(&store);
    let parked = image(&store);
    let exact = replay(&store, BUDGET, false).unwrap();
    let mut final_image = image(&store);
    // SQLite retains an imported head even when it has no outbound batch.
    // The uninterrupted source retains only the outstanding reply and its current head.
    let source_history = final_image["history"].as_array().unwrap();
    assert_eq!(source_history.len(), 2);
    assert_eq!(source_history[0]["head"], final_image["head"]);
    assert_eq!(source_history[0]["parent"], "reply");
    assert_eq!(source_history[1]["head"]["revision"], "reply");
    assert_eq!(source_history[1]["parent"], Json::Null);
    assert_eq!(
        parked["history"],
        json!([{ "head": parked["head"], "parent": null }])
    );
    final_image["history"] = json!([
        source_history[0],
        parked["history"][0],
        { "head": source_history[1]["head"], "parent": "parked" }
    ]);

    let file = source.path().with_extension("json");
    fs::write(&file, serde_json::to_vec(&parked).unwrap()).unwrap();
    let warm = cold::Fixture::new();
    let store = SqliteStore::open(warm.path()).unwrap();
    let checkpoint = LogicalCheckpoint::from_json(&parked, LINEAGE_HEX).unwrap();
    store.import_transfer(&checkpoint, LINEAGE_HEX).unwrap();
    for budget in [0, exact - 1] {
        assert_eq!(replay(&store, budget, true), None);
        assert_image(&store, &parked);
    }
    assert_eq!(replay(&store, exact, false), Some(exact));
    assert_image(&store, &final_image);

    let cold = cold::Fixture::new();
    for budget in [0, exact - 1] {
        child(&cold.path(), &file, "refund", budget);
    }
    child(&cold.path(), &file, "exact", exact);
    assert_image(&SqliteStore::open(cold.path()).unwrap(), &final_image);
}

#[test]
fn slice_result_debit_rolls_back_staged_coercion_hooks() {
    const SETUP: &str = r#"
        let trace = '';
        const text = '12345678901234567890123456789012345678901234567890123456789012345';
        function record(letter, byte) {
            trace += letter;
            out(new Uint8Array([byte]));
        }
        const receiver = {};
        receiver[Symbol.toPrimitive] = function () { record('R', 82); return text; };
        const start = { valueOf() { record('S', 83); return 0; } };
        const end = { valueOf() { record('E', 69); return 65; } };
    "#;
    const SLICE: &str = "String.prototype.slice.call(receiver, start, end);";
    const BEFORE: &str = "trace === ''";
    const AFTER: &str = "trace === 'RSE'";
    let fixture = cold::Fixture::new();
    let store = SqliteStore::open(fixture.path()).unwrap();
    let mut group = store.begin(None).unwrap();
    create_string_code_units_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: 1,
        }],
    )
    .unwrap();
    for source in [SETUP, SLICE, BEFORE, AFTER] {
        install(&mut group, PROFILE, source);
    }
    assert!(matches!(
        run_delivery(&mut group, 1, SETUP, BUDGET).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    publish(group, "before");
    let head = store.snapshot().unwrap().unwrap();
    let parked = checkpoint_points::points(&fixture.path());

    let expected = Value::String(
        "12345678901234567890123456789012345678901234567890123456789012345"
            .encode_utf16()
            .collect(),
    );
    let exact = {
        let mut group = cold::Observed::new(store.begin(Some(&head.revision)).unwrap());
        let (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(value))) =
            evaluate(&mut group, 1, SLICE, BUDGET).unwrap()
        else {
            panic!("unbounded slice delivery failed");
        };
        assert_eq!(value, expected);
        assert_eq!(group.trace.outputs, b"RSE");
        group.discard().unwrap();
        fuel.consumed
    };
    // Copying 65 units costs two credits, followed by SetCompletion and
    // ReturnScript. Stop with zero or one credit available for the copy.
    let before_copy = exact - 4;
    for budget in [before_copy, before_copy + 1, exact - 1] {
        let mut group = cold::Observed::new(store.begin(Some(&head.revision)).unwrap());
        let (DeliveryProgress::FuelExhausted { fuel }, None) =
            evaluate(&mut group, 1, SLICE, budget).unwrap()
        else {
            panic!("slice delivered with {budget} credits");
        };
        assert_eq!(fuel.initial, budget);
        let consumed = if budget < exact - 2 {
            before_copy
        } else {
            budget
        };
        assert_eq!(fuel.consumed, consumed);
        assert_eq!(fuel.remaining, budget - consumed);
        assert_eq!(group.trace.outputs, b"RSE");
        check(&mut group, PROFILE, BEFORE);
        group.discard().unwrap();
        assert_eq!(store.snapshot().unwrap(), Some(head.clone()));
        assert!(store.batch(&head, "after").unwrap().is_none());
        assert_eq!(checkpoint_points::points(&fixture.path()), parked);
    }

    let mut group = store.begin(Some(&head.revision)).unwrap();
    let (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(value))) =
        evaluate(&mut group, 1, SLICE, exact).unwrap()
    else {
        panic!("exact-budget slice replay failed");
    };
    assert_eq!(value, expected);
    assert_eq!((fuel.consumed, fuel.remaining), (exact, 0));
    publish(group, "after");
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, "after").unwrap().unwrap();
    assert_eq!(batch.len(), 3);
    for (ordinal, (record, byte)) in batch.iter().zip(b"RSE").enumerate() {
        assert_eq!((record.ordinal, record.tag), (ordinal as u64, 1));
        assert_eq!(record.payload, [*byte]);
    }
    let mut group = store.begin(Some(&head.revision)).unwrap();
    check(&mut group, PROFILE, AFTER);
    group.discard().unwrap();
}
