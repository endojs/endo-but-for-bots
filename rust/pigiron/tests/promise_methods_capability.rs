use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, NextHead, Publication, Store, StoreGroup},
    vm::{
        admit_guest_compartment, create_promise_methods_compartment, run_delivery,
        DeliveryProgress, Endowment, FuelAccounting,
    },
};

const PROFILE: ScriptProfile = ScriptProfile::PromiseMethods;
const BUDGET: u64 = 30_000;

fn install(group: &mut impl StoreGroup, source: &str) {
    let artifact = compile_artifact_for_profile(source, PROFILE)
        .unwrap_or_else(|error| panic!("compile {source}: {error:?}"));
    install_for_profile(group, 1, &artifact, PROFILE).unwrap();
}

fn execute(group: &mut impl StoreGroup, source: &str, budget: u64) -> FuelAccounting {
    match run_delivery(group, 1, source, budget).unwrap() {
        DeliveryProgress::Quiescent { fuel } => fuel,
        progress => panic!("run {source}: {progress:?}"),
    }
}

fn create(group: &mut impl StoreGroup) {
    create_promise_methods_compartment(
        group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 7,
        }],
    )
    .unwrap();
    let source = "function out(x) { emit(new Uint8Array([x])); }";
    install(group, source);
    execute(group, source, BUDGET);
}

fn publish(group: impl StoreGroup, revision: &str) {
    let result = group.commit(
        NextHead {
            revision: revision.into(),
            format_version: "10".into(),
            consumer: vec![],
        },
        &[],
    );
    assert!(matches!(result, Publication::Committed(_)), "{result:?}");
}

fn outputs(store: &impl Store, revision: &str) -> Vec<u8> {
    let head = store.snapshot().unwrap().unwrap();
    store
        .batch(&head, revision)
        .unwrap()
        .unwrap_or_default()
        .into_iter()
        .map(|output| {
            assert_eq!(output.tag, 7);
            let [byte] = output.payload.as_slice() else {
                panic!("unexpected output payload {:?}", output.payload);
            };
            *byte
        })
        .collect()
}

#[test]
fn generic_species_effects_and_native_resolver_job_completion() {
    let source = r#"
        var marker = {};
        var result = {};
        var settings = {};
        function C(executor) {
            out(arguments.length === 1 && executor.length === 2 ? 3 : 99);
            executor(Promise.prototype.then, Promise.prototype.then);
            return result;
        }
        var p = Promise.resolve(10);
        Object.defineProperty(p, 'constructor', { get: function () {
            out(this === p ? 1 : 99);
            return settings;
        } });
        Object.defineProperty(settings, Symbol.species, { get: function () {
            out(this === settings ? 2 : 99);
            return C;
        } });
        var returned = p.then(function (x) { out(x); });
        out(returned === result ? 4 : 99);
        Promise.resolve(11).then(out);
    "#;
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create(&mut group);
    install(&mut group, source);
    execute(&mut group, source, BUDGET);
    publish(group, "native");
    // Promise.prototype.then throws with the required undefined receiver.
    assert_eq!(outputs(&store, "native"), [1, 2, 3, 4, 10, 11]);
}

#[test]
fn generic_reaction_validates_unused_endowment_resolver_before_handler() {
    use pigiron::{
        heap::{Heap, Native, Value},
        store::{Change, PointKey, Space, StoreErrorKind},
        vm::compartment_global,
    };

    let setup = r#"
        var release;
        var pending = new Promise(function (resolve) { release = resolve; });
        function C(executor) { executor(function () {}, spare); }
        var options = {};
        options[Symbol.species] = C;
        Object.defineProperty(pending, 'constructor', { value: options });
        pending.then(function (x) { emit(new Uint8Array([x])); });
    "#;
    let settle = "release(8);";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_promise_methods_compartment(
        &mut group,
        1,
        &[
            Endowment {
                name: "emit".into(),
                tag: 7,
            },
            Endowment {
                name: "spare".into(),
                tag: 8,
            },
        ],
    )
    .unwrap();
    install(&mut group, setup);
    install(&mut group, settle);
    execute(&mut group, setup, BUDGET);
    let global = compartment_global(&mut group, 1).unwrap().unwrap();
    let Value::Native(Native::ByteOut { identity, tag }) = Heap::for_initialization(&mut group)
        .get_property(global, &"spare".encode_utf16().collect::<Vec<_>>())
        .unwrap()
    else {
        panic!("spare must be a byte-output endowment");
    };
    let key = PointKey {
        space: Space::Execution,
        key: [
            b"script-endowment-home/".as_slice(),
            &identity.to_bytes(),
            &tag.to_be_bytes(),
        ]
        .concat(),
    };
    publish(group, "enrolled");

    let mut group = store.begin(Some("enrolled")).unwrap();
    let before = execute(&mut group, settle, BUDGET);
    drop(group);

    let mut group = store.begin(Some("enrolled")).unwrap();
    group.stage_group(&[Change::Delete(key)]).unwrap();
    assert_eq!(
        run_delivery(&mut group, 1, settle, BUDGET)
            .unwrap_err()
            .kind,
        StoreErrorKind::Corrupt
    );
    drop(group);

    let mut group = store.begin(Some("enrolled")).unwrap();
    assert_eq!(execute(&mut group, settle, before.consumed).remaining, 0);
    publish(group, "validated");
    assert_eq!(outputs(&store, "validated"), [8]);
}

#[test]
fn pending_generic_resolver_in_its_own_compartment_survives_reopen_and_exact_retry() {
    let store = MemoryStore::new();
    check_pending_generic_resolver(|| store.clone());
}

fn check_pending_generic_resolver<S: Store>(open: impl Fn() -> S) {
    let setup = r#"
        var child = new Compartment({ out: out });
        var yes, no;
        var p = new Promise(function (resolve) { yes = resolve; });
        var q = new Promise(function (_, reject) { no = reject; });
    "#;
    let child = r#"
        let ownGlobal = globalThis;
        ({
            resolve: function (x) {
                out(this === undefined && globalThis === ownGlobal && arguments.length === 1
                    ? x : 99);
                throw x;
            },
            reject: function (x) {
                out(this === undefined && globalThis === ownGlobal && arguments.length === 1
                    && x === undefined ? 12 : 99);
                throw x;
            }
        });
    "#;
    let register = format!(
        r#"
        var foreign = child.evaluate({child:?});
        var result = {{}};
        function C(executor) {{
            executor(foreign.resolve, foreign.reject);
            return result;
        }}
        var constructors = {{}};
        constructors[Symbol.species] = C;
        Object.defineProperty(p, 'constructor', {{ value: constructors }});
        Object.defineProperty(q, 'constructor', {{ value: constructors }});
        out(p.then() === result && q.then(undefined, function (reason) {{
            if (reason === 42) throw undefined;
            throw 99;
        }}) === result ? 1 : 99);
        constructors[Symbol.species] = function () {{ throw 99; }};
        Promise.resolve(2).then(out);
        "#
    );
    let settle = r#"
        yes(11);
        Promise.resolve(13).then(out);
        no(42);
        out(10);
    "#;
    let store = open();
    let mut group = store.begin(None).unwrap();
    create(&mut group);
    for source in [setup, &register, settle] {
        install(&mut group, source);
    }
    execute(&mut group, setup, BUDGET);
    let child_artifact = compile_artifact_for_profile(child, PROFILE).unwrap();
    admit_guest_compartment(&mut group, 1, "child", &child_artifact).unwrap();
    execute(&mut group, &register, BUDGET);
    publish(group, "registered");
    assert_eq!(outputs(&store, "registered"), [1, 2]);
    drop(store);

    let store = open();
    let mut uninterrupted = store.begin(Some("registered")).unwrap();
    let expected = execute(&mut uninterrupted, settle, BUDGET);
    assert_eq!(expected.schedule, "pigiron-script-work-10");
    drop(uninterrupted);

    let mut group = store.begin(Some("registered")).unwrap();
    // The final job runs the custom rejection resolver, so the short retry
    // runs out of fuel inside that call after it has staged its output.
    let short = run_delivery(&mut group, 1, settle, expected.consumed - 1).unwrap();
    assert!(matches!(short, DeliveryProgress::FuelExhausted { .. }));
    let retried = execute(&mut group, settle, expected.consumed);
    assert_eq!(retried.consumed, expected.consumed);
    assert_eq!(retried.remaining, 0);
    publish(group, "settled");
    assert_eq!(outputs(&store, "settled"), [10, 11, 13, 12]);
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
#[test]
fn pending_generic_resolver_survives_sqlite_reopen_and_exact_retry() {
    use pigiron::sqlite::SqliteStore;
    use std::{fs, path::PathBuf};

    struct Fixture(PathBuf);

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    let fixture = (0..)
        .find_map(|serial| {
            let directory = std::env::temp_dir().join(format!(
                "pigiron-promise-methods-capability-{}-{serial}",
                std::process::id()
            ));
            match fs::create_dir(&directory) {
                Ok(()) => Some(Fixture(directory)),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => None,
                Err(error) => panic!("create fixture: {error}"),
            }
        })
        .unwrap();
    check_pending_generic_resolver(|| SqliteStore::open(fixture.0.join("fixture.sqlite")).unwrap());
}
