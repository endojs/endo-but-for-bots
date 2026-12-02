use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{MemoryStore, NextHead, PointKey, Publication, Space, Store, StoreGroup},
    vm::{
        create_promise_compartment, run_delivery, DeliveryProgress, Endowment, FuelAccounting,
        PROMISE_SCHEDULE,
    },
};
use pigiron_promise_codec::{decode_job_queue, job_queue_key};

const COMPARTMENT: u64 = 1;
const TAG: u32 = 7;
const BUDGET: u64 = 10_000;

fn provision(group: &mut impl StoreGroup, sources: &[&str]) {
    create_promise_compartment(
        group,
        COMPARTMENT,
        &[Endowment {
            name: "emit".into(),
            tag: TAG,
        }],
    )
    .unwrap();
    for source in sources {
        let artifact = compile_artifact_for_profile(source, ScriptProfile::Promise)
            .unwrap_or_else(|error| panic!("compile {source}: {error:?}"));
        install_for_profile(group, COMPARTMENT, &artifact, ScriptProfile::Promise)
            .unwrap_or_else(|error| panic!("install {source}: {error:?}"));
    }
}

fn execute(group: &mut impl StoreGroup, source: &str, budget: u64) -> FuelAccounting {
    match run_delivery(group, COMPARTMENT, source, budget).unwrap() {
        DeliveryProgress::Quiescent { fuel } => {
            assert_eq!(fuel.schedule, PROMISE_SCHEDULE);
            assert_eq!(fuel.initial, budget);
            assert_eq!(fuel.consumed + fuel.remaining, budget);
            fuel
        }
        progress => panic!("run {source}: {progress:?}"),
    }
}

fn publish(group: impl StoreGroup, revision: &str) {
    let result = group.commit(
        NextHead {
            revision: revision.into(),
            format_version: "2".into(),
            consumer: Vec::new(),
        },
        &[],
    );
    assert!(matches!(result, Publication::Committed(_)), "{result:?}");
}

fn assert_outputs(store: &impl Store, revision: &str, expected: &[u8]) {
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(head.format_version, "2");
    let outputs = store.batch(&head, revision).unwrap().unwrap();
    assert_eq!(outputs.len(), expected.len(), "{outputs:?}");
    for (output, expected_byte) in outputs.iter().zip(expected) {
        assert_eq!(output.tag, TAG);
        assert_eq!(output.payload, [*expected_byte]);
    }
}

fn queue_key() -> PointKey {
    PointKey {
        space: Space::Execution,
        key: job_queue_key().to_vec(),
    }
}

fn assert_cursor(store: &impl Store, expected_head: u64) {
    let head = store.snapshot().unwrap().unwrap();
    let [record] = store
        .read(&head, &[queue_key()])
        .unwrap()
        .try_into()
        .unwrap();
    let queue = decode_job_queue(&record.unwrap()).unwrap();
    assert_eq!(queue.head, expected_head);
    assert_eq!(queue.count, 0);
}

const OUT: &str = "function out(x) { emit(new Uint8Array([x])); }";

#[test]
fn reaction_and_thenable_jobs_run_in_fifo_order_after_script_throw() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    let source = "
        let resolve;
        let p = new Promise(function (yes, no) {
            resolve = yes;
            out(this === undefined && yes !== no ? 1 : 99);
        });
        let q = p.then(function () {
            out(4);
            p.then(function () { out(6); });
            let t = { then: function (yes) {
                out(this === t ? 7 : 99);
                yes(8);
                throw 99;
            } };
            return t;
        });
        p.then(function () { out(5); });
        q.then(out, function () { out(99); });
        out(q !== p ? 2 : 99);
        resolve(9);
        out(3);
        throw 98;
    ";
    provision(&mut group, &[OUT, source]);
    execute(&mut group, OUT, BUDGET);
    execute(&mut group, source, BUDGET);
    publish(group, "fifo");
    assert_outputs(&store, "fifo", &[1, 2, 3, 4, 5, 6, 7, 8]);
    assert_cursor(&store, 5);
}

#[test]
fn adoption_propagates_rejection_identity_and_recovery() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    let source = "
        let marker = {};
        let reject;
        let source = new Promise(function (yes, no) { reject = no; });
        let target = new Promise(function (yes) { yes(source); });
        let forwarded = target.then(function () { out(99); });
        let recovered = forwarded.then(undefined, function (reason) {
            out(reason === marker ? 2 : 99);
            throw reason;
        }).then(undefined, function (reason) {
            out(reason === marker ? 3 : 99);
            return 4;
        });
        recovered.then(out);
        reject(marker);
        out(1);
    ";
    provision(&mut group, &[OUT, source]);
    execute(&mut group, OUT, BUDGET);
    execute(&mut group, source, BUDGET);
    publish(group, "adopt");
    assert_outputs(&store, "adopt", &[1, 2, 3, 4]);
    assert_cursor(&store, 6);
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
mod native {
    use super::*;
    use pigiron::sqlite::SqliteStore;
    use std::{
        fs,
        path::PathBuf,
        sync::atomic::{AtomicUsize, Ordering},
    };

    const SETUP: &str = "
        let originalResolve;
        let originalReject;
        let freshResolve;
        let freshReject;
        let freshAlias;
        let calls = 0;
        let p = new Promise(function (yes, no) {
            originalResolve = yes;
            originalReject = no;
        });
        let originalAlias = originalResolve;
        let rejectionAlias = originalReject;
        p.then(function (value) { calls = calls + 1; out(value); },
            function () { out(99); });
        p.then(function (value) { calls = calls + 1; out(value + 1); },
            function () { out(99); });
        let t = { then: function (yes, no) {
            out(this === t ? 2 : 99);
            freshResolve = yes;
            freshAlias = yes;
            freshReject = no;
        } };
        originalAlias(t);
        t.then = function () { out(99); };
        out(1);
    ";

    const SETTLE: &str = "
        out(originalAlias === originalResolve &&
            rejectionAlias === originalReject &&
            originalAlias !== rejectionAlias &&
            freshAlias === freshResolve &&
            freshAlias !== originalAlias &&
            freshAlias !== freshReject ? 3 : 99);
        originalReject(99);
        freshAlias(7);
        freshReject(99);
        out(calls === 0 ? 4 : 99);
    ";

    const VERIFY: &str = "
        out(freshAlias === freshResolve && calls === 2 ? 5 : 99);
        p.then(out, function () { out(99); });
        freshResolve(99);
        originalResolve(99);
    ";

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            static SERIAL: AtomicUsize = AtomicUsize::new(0);
            loop {
                let directory = std::env::temp_dir().join(format!(
                    "pigiron-promise-{}-{}",
                    std::process::id(),
                    SERIAL.fetch_add(1, Ordering::Relaxed)
                ));
                match fs::create_dir(&directory) {
                    Ok(()) => return Self(directory),
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                    Err(error) => panic!("create fixture: {error}"),
                }
            }
        }

        fn open(&self) -> SqliteStore {
            SqliteStore::open(self.0.join("fixture.sqlite")).unwrap()
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn setup(store: &SqliteStore) -> FuelAccounting {
        let mut group = store.begin(None).unwrap();
        provision(&mut group, &[OUT, SETUP, SETTLE, VERIFY]);
        execute(&mut group, OUT, BUDGET);
        let fuel = execute(&mut group, SETUP, BUDGET);
        publish(group, "pending");
        assert_outputs(store, "pending", &[1, 2]);
        assert_cursor(store, 1);
        fuel
    }

    fn verify(store: &SqliteStore) -> FuelAccounting {
        let mut group = store.begin(Some("settled")).unwrap();
        let fuel = execute(&mut group, VERIFY, BUDGET);
        publish(group, "verified");
        assert_outputs(store, "verified", &[5, 7]);
        assert_cursor(store, 4);
        fuel
    }

    #[test]
    fn reopened_pending_promises_match_uninterrupted_execution_after_rollback() {
        let control_fixture = Fixture::new();
        let control = control_fixture.open();
        let setup_fuel = setup(&control);
        let mut group = control.begin(Some("pending")).unwrap();
        let control_fuel = execute(&mut group, SETTLE, BUDGET);
        publish(group, "settled");
        assert_outputs(&control, "settled", &[3, 4, 7, 8]);
        assert_cursor(&control, 3);
        let verify_fuel = verify(&control);

        let replay_fixture = Fixture::new();
        assert_eq!(setup(&replay_fixture.open()), setup_fuel);
        let replay = replay_fixture.open();
        assert_outputs(&replay, "pending", &[1, 2]);
        assert_cursor(&replay, 1);

        let mut group = replay.begin(Some("pending")).unwrap();
        let queue_before = group.read(&[queue_key()]).unwrap();
        let short_budget = control_fuel.consumed - 1;
        let exhausted = run_delivery(&mut group, COMPARTMENT, SETTLE, short_budget).unwrap();
        assert_eq!(
            exhausted,
            DeliveryProgress::FuelExhausted {
                fuel: FuelAccounting {
                    schedule: PROMISE_SCHEDULE,
                    initial: short_budget,
                    consumed: short_budget,
                    remaining: 0,
                },
            }
        );
        assert_eq!(group.read(&[queue_key()]).unwrap(), queue_before);

        let replay_fuel = execute(&mut group, SETTLE, control_fuel.consumed);
        assert_eq!(replay_fuel.consumed, control_fuel.consumed);
        assert_eq!(replay_fuel.remaining, 0);
        publish(group, "settled");
        assert_outputs(&replay, "settled", &[3, 4, 7, 8]);
        assert_cursor(&replay, 3);
        assert_eq!(verify(&replay), verify_fuel);
    }
}

#[test]
fn then_getter_observes_the_claimed_gate_and_rejects_with_its_throw() {
    use pigiron::{
        heap::{encode_value, Heap, Value},
        store::Change,
        vm::compartment_global,
    };

    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    let setup = "
        globalThis.fixture = {};
        globalThis.getter = function () {
            out(this === fixture ? 1 : 99);
            reject(99);
            throw marker;
        };
        let marker = {};
        let resolve;
        let reject;
        let p = new Promise(function (yes, no) { resolve = yes; reject = no; });
    ";
    let run = "
        resolve(fixture);
        out(2);
        p.then(function () { out(99); }, function (reason) {
            out(reason === marker ? 3 : 99);
        });
    ";
    provision(&mut group, &[OUT, setup, run]);
    execute(&mut group, OUT, BUDGET);
    execute(&mut group, setup, BUDGET);
    let global = compartment_global(&mut group, COMPARTMENT)
        .unwrap()
        .unwrap();
    let mut heap = Heap::for_initialization(&mut group);
    let fixture = heap
        .get_property(global, &"fixture".encode_utf16().collect::<Vec<_>>())
        .unwrap();
    let Value::Object(object) = fixture else {
        panic!("expected fixture object, got {fixture:?}");
    };
    let getter = heap
        .get_property(global, &"getter".encode_utf16().collect::<Vec<_>>())
        .unwrap();
    let getter = encode_value(&getter);
    let mut key = vec![0x02];
    key.extend(object.to_bytes());
    key.extend("then".encode_utf16().flat_map(u16::to_be_bytes));
    let mut accessor = vec![0x08, 0x02, u8::try_from(getter.len()).unwrap()];
    accessor.extend(getter);
    group
        .stage_group(&[Change::Put(
            PointKey {
                space: Space::Heap,
                key,
            },
            accessor,
        )])
        .unwrap();
    execute(&mut group, run, BUDGET);
    publish(group, "getter");
    assert_outputs(&store, "getter", &[1, 2, 3]);
    assert_cursor(&store, 1);
}

#[test]
fn self_resolution_and_executor_throw_reject_in_job_order() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    let source = "
        let resolve;
        let p = new Promise(function (yes) { resolve = yes; });
        let intrinsicThen = p.then;
        p.then = function () { out(99); };
        out(p.then !== intrinsicThen && delete p.then && p.then === intrinsicThen ? 1 : 99);
        p.then(undefined, function (reason) {
            out(reason.constructor === TypeError ? 3 : 99);
            throw 5;
        }).then(undefined, out);
        resolve(p);
        let q = new Promise(function () { throw 4; });
        q.then(undefined, out);
        out(2);
    ";
    provision(&mut group, &[OUT, source]);
    execute(&mut group, OUT, BUDGET);
    execute(&mut group, source, BUDGET);
    publish(group, "self");
    assert_outputs(&store, "self", &[1, 2, 3, 4, 5]);
    assert_cursor(&store, 3);
}

#[test]
fn reaction_quota_checks_follow_the_phase_debit_and_roll_back_output() {
    const QUOTA_BUDGET: u64 = 1_000_000;
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    let setup = "
        let p = new Promise(function () {});
        for (let i = 0; i < 1024; i = i + 1) {
            p.then(undefined, undefined);
        }
        out(1);
    ";
    let excess = "out(99); p.then(out); out(98);";
    let verify = "out(2);";
    provision(&mut group, &[OUT, setup, excess, verify]);
    execute(&mut group, OUT, BUDGET);
    execute(&mut group, setup, QUOTA_BUDGET);

    let progress = run_delivery(&mut group, COMPARTMENT, excess, BUDGET).unwrap();
    let DeliveryProgress::ResourceExhausted {
        resource: "promise-reactions",
        fuel,
    } = progress
    else {
        panic!("expected reaction quota exhaustion, got {progress:?}");
    };
    assert_eq!(fuel.schedule, PROMISE_SCHEDULE);
    let short_budget = fuel.consumed - 1;
    assert_eq!(
        run_delivery(&mut group, COMPARTMENT, excess, short_budget).unwrap(),
        DeliveryProgress::FuelExhausted {
            fuel: FuelAccounting {
                schedule: PROMISE_SCHEDULE,
                initial: short_budget,
                consumed: short_budget,
                remaining: 0,
            },
        },
    );

    execute(&mut group, verify, BUDGET);
    publish(group, "quota");
    assert_outputs(&store, "quota", &[1, 2]);
    assert_cursor(&store, 0);
}

#[test]
fn queue_wrap_preserves_fifo_and_publishes_the_wrapped_cursor() {
    use pigiron::store::Change;
    use pigiron_promise_codec::encode_job_queue;
    use pigiron_promise_jobs::JobQueue;

    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    let source = "
        let resolve;
        let p = new Promise(function (yes) { resolve = yes; });
        p.then(function () { out(2); p.then(function () { out(4); }); });
        p.then(function () { out(3); });
        resolve(0);
        out(1);
    ";
    provision(&mut group, &[OUT, source]);
    group
        .stage_group(&[Change::Put(
            queue_key(),
            encode_job_queue(JobQueue {
                head: u64::MAX,
                count: 0,
            })
            .as_slice()
            .to_vec(),
        )])
        .unwrap();
    execute(&mut group, OUT, BUDGET);
    execute(&mut group, source, BUDGET);
    publish(group, "wrap");
    assert_outputs(&store, "wrap", &[1, 2, 3, 4]);
    assert_cursor(&store, 2);
}

#[test]
fn primitive_resolution_without_reactions_charges_two_more_credits_than_a_used_gate() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    let setup = "
        let resolve;
        let p = new Promise(function (yes) { resolve = yes; });
    ";
    let resolve = "resolve(7); out(1);";
    let verify = "p.then(out, function () { out(99); });";
    provision(&mut group, &[OUT, setup, resolve, verify]);
    execute(&mut group, OUT, BUDGET);
    execute(&mut group, setup, BUDGET);
    let open = execute(&mut group, resolve, BUDGET);
    let used = execute(&mut group, resolve, BUDGET);
    assert_eq!(open.consumed, used.consumed + 2);
    execute(&mut group, verify, BUDGET);
    publish(group, "resolved");
    assert_outputs(&store, "resolved", &[1, 1, 7]);
    assert_cursor(&store, 1);
}
