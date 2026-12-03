//! Native runtime and recovery witnesses for profile 39.
#![forbid(unsafe_code)]
#![cfg(all(
    feature = "native-sqlite",
    feature = "conformance-cli",
    not(target_arch = "wasm32")
))]

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, NextHead, Publication, Store, StoreGroup},
    vm::{
        create_optional_chains_and_logical_assignment_compartment, evaluate, DeliveryProgress,
        Endowment, Evaluation,
    },
};

const PROFILE: ScriptProfile = ScriptProfile::OptionalChainsAndLogicalAssignment;
const BUDGET: u64 = 1_000_000;

fn install(group: &mut impl StoreGroup, sources: &[&str]) {
    create_optional_chains_and_logical_assignment_compartment(
        group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 39,
        }],
    )
    .unwrap();
    for source in sources {
        let code = compile_artifact_for_profile(source, PROFILE)
            .unwrap_or_else(|error| panic!("{error:?}: {source}"));
        install_for_profile(group, 1, &code, PROFILE).unwrap();
    }
}

fn check(group: &mut impl StoreGroup, source: &str, budget: u64) -> u64 {
    let (progress, result) = evaluate(group, 1, source, budget).unwrap();
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("{progress:?}");
    };
    assert_eq!(fuel.schedule, PROFILE.schedule());
    assert!(
        matches!(result, Some(Evaluation::Completed(Value::Bool(true)))),
        "{result:?}: {source}"
    );
    fuel.consumed
}

fn publish(group: impl StoreGroup, revision: &str) {
    let format_version = group.checkpoint_format().into();
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version,
                consumer: vec![],
            },
            &[]
        ),
        Publication::Committed(_)
    ));
}

#[test]
fn optional_references_supply_receivers_to_calls_spread_and_tags() {
    let source = r#"
        let log = '';
        const obj = {mark: 7, get m() { log += 'g'; return function (n) { return this.mark + n; }; },
          tag(site, n) { return this.mark + n + site[0].length; }};
        const nil = null;
        const a = obj?.m(1), b = (obj?.m)(2), c = (obj?.m)?.(...[3]);
        const d = (obj?.tag)`x${4}`;
        class C {
          #m(n) { return this.mark + n; }
          mark = 8;
          run(o) { return (o?.#m)?.(...[5]); }
        }
        const instance = new C();
        let skip = nil?.[log += 'K'](log += 'A').x;
        let deleted = delete nil?.[log += 'D'];
        let threw = false;
        try { (nil?.m)(log += 'a'); } catch (error) { threw = error instanceof TypeError; }
        a === 8 && b === 9 && c === 10 && d === 12 && instance.run(instance) === 13
          && instance.run(nil) === undefined && skip === undefined && deleted && threw && log === 'ggga';
    "#;
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    install(&mut group, &[source]);
    check(&mut group, source, BUDGET);
}

#[test]
fn logical_member_gets_and_sets_follow_ecmascript_reference_order() {
    let source = r#"
        let log = '', written, receiver;
        const key = { [Symbol.toPrimitive]() { log += 'k'; return 'x'; } };
        let target = {get x() {log += 'g'; return 0;}, set x(v) { log += 's'; written = v; receiver = this; }};
        const original = target;
        const value = (target[key] ||= (log += 'r', target = {}, 5));
        try { null[(log += 'e', key)] ||= (log += '?'); } catch (error) {
            if (!(error instanceof TypeError)) throw error;
        }
        class Base {}
        class Derived extends Base {
            constructor() { super[(log += '!', key)] ||= 1; }
        }
        try { new Derived(); } catch (error) {
            if (!(error instanceof ReferenceError)) throw error;
        }
        class C {
            #x = 2;
            #m() {}
            read() { return this.#x; }
            run() {
              const skipped = this.#m ||= (log += '?');
              const nested = this.#x &&= (original.x ??= (log += '?'));
              try { this.#m &&= (log += 'w', 6); }
              catch (error) { if (!(error instanceof TypeError)) throw error; }
              return typeof skipped === 'function' && nested === 0;
            }
        }
        const c = new C();
        value === 5 && written === 5 && receiver === original && c.run()
            && c.read() === 0 && log === 'kgrsegw';
    "#;
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    install(&mut group, &[source]);
    check(&mut group, source, BUDGET);
}

fn exact_and_one_short(store: &MemoryStore, before: &str, source: &str) {
    let mut baseline = store.begin(Some(before)).unwrap();
    let cost = check(&mut baseline, source, BUDGET);
    baseline.discard().unwrap();

    let mut retry = store.begin(Some(before)).unwrap();
    assert!(matches!(
        evaluate(&mut retry, 1, source, cost - 1).unwrap(),
        (DeliveryProgress::FuelExhausted { .. }, None)
    ));
    assert_eq!(check(&mut retry, source, cost), cost);
    publish(retry, "finished");
}

#[test]
fn dispatch_meter_and_outputs_are_atomic_for_each_arm_and_optional_skip() {
    let seed = "let calls = 0; const obj = {x: 0}; true;";
    for (source, output) in [
        (
            "function output() { calls++; emit(new Uint8Array([7])); return 2; }
             (obj.x ||= output()) === 2 && obj.x === 2 && calls === 1;",
            Some(7),
        ),
        (
            "function output() { calls++; emit(new Uint8Array([8])); return 2; }
             (obj.x &&= output()) === 0 && calls === 0;",
            None,
        ),
        (
            "const nil = null;
             nil?.(emit(new Uint8Array([9]))) === undefined && calls === 0;",
            None,
        ),
    ] {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        install(&mut group, &[seed, source]);
        check(&mut group, seed, BUDGET);
        publish(group, "seeded");
        exact_and_one_short(&store, "seeded", source);
        let head = store.snapshot().unwrap().unwrap();
        let batch = store.batch(&head, "finished").unwrap();
        if let Some(byte) = output {
            let batch = batch.unwrap();
            assert_eq!(batch.len(), 1);
            assert_eq!(batch[0].payload, [byte]);
        } else {
            assert!(batch.is_none());
        }
    }
}

const YIELD_SEED: &str = r#"
    class Return { constructor(o) { return o; } }
    class C extends Return {
      #n;
      static *update(o) { return [{x: 1}.x &&= (o.#n ??= yield 10), C.read(o)]; }
      static read(o) { return o.#n; }
    }
    new C(Map);
    const gen = C.update(Map);
    gen.next().value === 10 && C.read(Map) === undefined;
"#;
const YIELD_RESUME: &str = r#"
    const done = gen.next(11);
    emit(new Uint8Array([done.value[0], done.value[1]]));
    done.done && C.read(Map) === 11;
"#;

#[test]
fn resume_retries_a_nested_private_write_with_the_original_native_receiver() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    install(&mut group, &[YIELD_SEED, YIELD_RESUME]);
    check(&mut group, YIELD_SEED, BUDGET);
    publish(group, "seeded");
    exact_and_one_short(&store, "seeded", YIELD_RESUME);
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, "finished").unwrap().unwrap();
    assert_eq!(batch.len(), 1);
    assert_eq!(batch[0].payload, [11, 11]);
}

#[test]
fn cold_generator_return_retires_a_valid_private_receiver_without_setting_it() {
    const RETURN: &str =
        "const r = gen.return(23); r.done && r.value === 23 && C.read(Map) === undefined;";
    let fixture = cold::Fixture::new();
    let path = fixture.path();
    {
        let store = pigiron::sqlite::SqliteStore::open(&path).unwrap();
        let mut group = store.begin(None).unwrap();
        install(&mut group, &[YIELD_SEED, RETURN]);
        check(&mut group, YIELD_SEED, BUDGET);
        publish(group, "seeded");
    }
    let store = pigiron::sqlite::SqliteStore::open(&path).unwrap();
    let mut group = store.begin(Some("seeded")).unwrap();
    check(&mut group, RETURN, BUDGET);
    publish(group, "finished");
}

#[path = "support/checkpoint_points.rs"]
#[allow(dead_code)]
mod checkpoint_points;
#[path = "support/cold.rs"]
#[allow(dead_code)]
mod cold;

#[test]
fn cold_restore_rejects_a_nonobject_in_the_verified_private_receiver_slot() {
    use pigiron::{
        heap::{decode_value, encode_value},
        sqlite::SqliteStore,
        store::StoreErrorKind,
    };

    const RETURN: &str = "gen.return(23);";
    let fixture = cold::Fixture::new();
    let path = fixture.path();
    {
        let store = SqliteStore::open(&path).unwrap();
        let mut group = store.begin(None).unwrap();
        install(&mut group, &[YIELD_SEED, YIELD_RESUME, RETURN]);
        check(&mut group, YIELD_SEED, BUDGET);
        publish(group, "seeded");
    }
    let points = checkpoint_points::points(&path);
    let [key] = points
        .iter()
        .filter_map(|(space, key, value)| {
            (*space == 3
                && key.starts_with(b"script-generator-value/")
                && matches!(decode_value(value), Ok(Value::Native(_))))
            .then_some(key)
        })
        .collect::<Vec<_>>()[..]
    else {
        panic!("expected one saved Native receiver");
    };
    let corrupt = rusqlite::Connection::open(&path).unwrap();
    assert_eq!(
        corrupt
            .execute(
                "UPDATE pigiron_record SET value=?1 WHERE space=3 AND key=?2",
                rusqlite::params![encode_value(&Value::Bool(true)), key],
            )
            .unwrap(),
        1
    );
    corrupt.close().unwrap();
    let before = checkpoint_points::points(&path);
    let store = SqliteStore::open(&path).unwrap();
    for source in [YIELD_RESUME, RETURN] {
        let mut group = store.begin(Some("seeded")).unwrap();
        let error = evaluate(&mut group, 1, source, BUDGET).unwrap_err();
        assert_eq!(error.kind, StoreErrorKind::Corrupt);
        assert!(error
            .diagnostic
            .contains("invalid continuation expression operand"));
        group.discard().unwrap();
    }
    assert_eq!(checkpoint_points::points(&path), before);
}

#[test]
fn resumed_super_assignment_keeps_canonical_symbol_base_and_effective_receiver() {
    let seed = r#"
        let keyChecks = 0, gets = 0, writes = 0, settle;
        const gate = new Promise(resolve => { settle = resolve; });
        const symbol = Symbol('symbol');
        const key = {
            [Symbol.toPrimitive]() {
                keyChecks++;
                return symbol;
            }
        };
        const original = {
            get [symbol]() { gets++; return this.entered; },
            set [symbol](v) { writes++; this.entered = v; },
            method() { return this.entered; }
        };
        const current = {
            set [symbol](v) { throw 'wrong base'; }
        };
        const home = {
            __proto__: original,
            async run() { return super[key] ||= await gate; },
            test() { return (super.method)?.(); }
        };
        const receiver = {entered: 0};
        let finished;
        home.run.call(receiver).then(value => { finished = value; });
        const tested = home.test.call(receiver);
        tested === 0 && keyChecks === 1 && gets === 1 && writes === 0;
    "#;
    let resume = r#"
        Object.setPrototypeOf(home, current);
        settle(6);
        true;
    "#;
    let probe = "receiver.entered === 6 && finished === 6 && keyChecks === 1 && gets === 1 && writes === 1;";
    let fixture = cold::Fixture::new();
    let path = fixture.path();
    {
        let store = pigiron::sqlite::SqliteStore::open(&path).unwrap();
        let mut group = store.begin(None).unwrap();
        install(&mut group, &[seed, resume, probe]);
        check(&mut group, seed, BUDGET);
        publish(group, "seeded");
    }
    {
        let store = pigiron::sqlite::SqliteStore::open(&path).unwrap();
        let mut group = store.begin(Some("seeded")).unwrap();
        check(&mut group, resume, BUDGET);
        check(&mut group, probe, BUDGET);
        publish(group, "resumed");
    }
}

#[cfg(feature = "browser-cli")]
#[test]
fn transfer_checks_the_private_receiver_shape_and_derived_super_receiver_authority() {
    use pigiron::{
        heap::{decode_value, encode_value, ObjectId},
        store::{transfer::LogicalCheckpoint, StoreErrorKind},
    };
    use serde_json::Value as JsonValue;

    const DERIVED_SEED: &str = r#"
        let settle;
        const gate = new Promise(resolve => { settle = resolve; });
        class Base {
            get x() { return 0; }
            set x(value) { this.mark = value; }
        }
        class Derived extends Base {
            constructor() {
                super();
                (async () => super.x ||= await gate)();
            }
        }
        const d = new Derived();
        d.mark === undefined;
    "#;

    for (source, prefix, replacement, diagnostic) in [
        (
            YIELD_SEED,
            b"script-generator-value/".as_slice(),
            Value::Bool(true),
            "invalid continuation expression operand",
        ),
        (
            DERIVED_SEED,
            b"script-async-value/".as_slice(),
            // The valid ordinary global Object cannot substitute for derived this.
            Value::Object(ObjectId::from_bytes(1u64.to_be_bytes())),
            "invalid continuation derived receiver operand",
        ),
    ] {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        install(&mut group, &[source]);
        check(&mut group, source, BUDGET);
        publish(group, "seeded");

        let mut image = store.export_checkpoint("chain").unwrap().to_json();
        LogicalCheckpoint::from_json(&image, "chain").unwrap();
        let rows = image["points"].as_array_mut().unwrap();
        let mut found = 0;
        for row in rows {
            let key: Vec<u8> = serde_json::from_value(row[0][1].clone()).unwrap();
            if !key.starts_with(prefix) {
                continue;
            }
            let value: Vec<u8> = serde_json::from_value(row[1].clone()).unwrap();
            let role = if source == YIELD_SEED {
                matches!(decode_value(&value), Ok(Value::Native(_)))
            } else {
                key.ends_with(&2u32.to_be_bytes())
            };
            if role {
                found += 1;
                row[1] = JsonValue::from(encode_value(&replacement));
            }
        }
        assert_eq!(found, 1);
        let error = LogicalCheckpoint::from_json(&image, "chain")
            .err()
            .expect("corrupted image accepted");
        assert_eq!(error.kind, StoreErrorKind::Corrupt);
        assert!(error.diagnostic.contains(diagnostic), "{error:?}");
    }
}
