#![forbid(unsafe_code)]
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use std::{
    env,
    num::NonZeroU128,
    path::Path,
    process::{self, Command},
};

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{Head, NextHead, Publication, DURABLE_SET_CONSUMER_MESSAGE_DELIVERY_FORMAT},
    vm::{
        admit_guest_compartment, create_durable_set_compartment, initialize_consumer_for_profile,
        open_consumer, recover_resolver, retain_resolver, run_delivery, run_resolver_delivery,
        DeliveryProgress, Endowment, Lineage, Origin, PinEntropy, Scalar,
    },
};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const PROFILE: ScriptProfile = ScriptProfile::DurableSet;
const LINEAGE: Lineage = Lineage::new([6; 32]);
const ORIGIN: Origin = Origin::new(LINEAGE, 1);
const BUDGET: u64 = 50_000;
const FORMAT: &str = DURABLE_SET_CONSUMER_MESSAGE_DELIVERY_FORMAT;
const CLEAR: &str = "globalThis.reply = undefined;";
const CREATE: &str = "
    globalThis.hidden = 200;
    let outer = 11;
    var child = new Compartment({ out: out });
    child.globalThis.back = function (method, pair, mapPrototype) {
        return hidden === 200 && outer === 11 && mapPrototype === Map.prototype
            && pair[0] === method && !(1 in pair) && pair[2] === pair
            && method() === 34;
    };
";
const CHILD: &str = "
    globalThis.hidden = 30;
    let outer = 2;
    let resolver;
    const pending = new Promise(function (resolve) { resolver = resolve; });
    let n = 0;
    const buffer = new ArrayBuffer(3);
    const a = new Uint8Array(buffer);
    const b = new Uint8Array(buffer, 1, 2);
    const method = harden(function () { n++; return hidden + outer + n; });
    const pair = [method, , undefined];
    pair[2] = pair;
    pending.then(function () {
        n++;
        b[0] = 78;
        out(new Uint8Array([1]));
    });
    (async function () {
        const text = await pending;
        const same = Object.getPrototypeOf(a) === Uint8Array.prototype;
        a[2] = 79;
        const valid = text === '\\uD800x' && same && a.buffer === b.buffer
            && a[1] === 78 && b[1] === 79 && back(method, pair, Map.prototype);
        out(new Uint8Array([valid ? 2 : 0]));
    })();
    pending.then(function () {
        out(new Uint8Array([n === 2 ? 3 : 0]));
    });
    resolver;
";

fn next(revision: &str) -> NextHead {
    NextHead {
        revision: revision.into(),
        format_version: FORMAT.into(),
        consumer: Vec::new(),
    }
}

fn provision(store: &SqliteStore) -> Head {
    let mut group = store.begin(None).unwrap();
    initialize_consumer_for_profile(&mut group, LINEAGE, PROFILE).unwrap();
    create_durable_set_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: 9,
        }],
    )
    .unwrap();
    let expose = format!("globalThis.reply = child.evaluate({CHILD:?});");
    for source in [CREATE, &expose, CLEAR] {
        let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
        install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    }
    assert!(matches!(
        run_delivery(&mut group, 1, CREATE, BUDGET).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    let artifact = compile_artifact_for_profile(CHILD, PROFILE).unwrap();
    admit_guest_compartment(&mut group, 1, "child", &artifact).unwrap();
    assert!(matches!(
        run_delivery(&mut group, 1, &expose, BUDGET).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    retain_resolver(
        &mut group,
        ORIGIN,
        &"reply".encode_utf16().collect::<Vec<_>>(),
        PinEntropy::new([7; 16]),
        "pending",
    )
    .unwrap()
    .unwrap();
    assert!(matches!(
        run_delivery(&mut group, 1, CLEAR, BUDGET).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    assert!(store.snapshot().unwrap().is_none());
    let Publication::Committed(_) = group.commit(next("pending"), &[]) else {
        panic!("provision")
    };
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(head.frontier, "3");
    assert!(store.batch(&head, "pending").unwrap().is_none());
    head
}

fn resume(store: &SqliteStore, abort: bool) -> (Head, u64) {
    let pending = store.snapshot().unwrap().unwrap();
    let token = recover_resolver(store, &pending, ORIGIN, NonZeroU128::new(1).unwrap())
        .unwrap()
        .unwrap();
    let mut group = open_consumer(store, &pending, LINEAGE).unwrap();
    let DeliveryProgress::Quiescent { fuel } = run_resolver_delivery(
        &mut group,
        ORIGIN,
        &token,
        Scalar::String(&[0xd800, 120]),
        BUDGET,
    )
    .unwrap() else {
        panic!("resume")
    };
    assert_eq!(store.snapshot().unwrap().unwrap(), pending);
    assert!(store.batch(&pending, "resumed").unwrap().is_none());
    if abort {
        process::exit(17);
    }
    let Publication::Committed(_) = group.commit(next("resumed"), &[]) else {
        panic!("publication")
    };
    (store.snapshot().unwrap().unwrap(), fuel.consumed)
}

#[test]
#[ignore = "subprocess entry"]
fn resume_child() {
    let path = env::var("PIGIRON_COMPARTMENT_RESTART_PATH").unwrap();
    let store = SqliteStore::open(Path::new(&path)).unwrap();
    let (_, fuel) = resume(
        &store,
        env::var_os("PIGIRON_COMPARTMENT_RESTART_ABORT").is_some(),
    );
    println!("RESUME_FUEL {fuel}");
}

#[test]
fn cross_compartment_async_jobs_preserve_identical_realm_and_aliases_on_restart() {
    let warm = cold::Fixture::new();
    let store = SqliteStore::open(warm.path()).unwrap();
    provision(&store);
    let (head, fuel) = resume(&store, false);
    assert_eq!(head.frontier, "4");
    let expected = store.batch(&head, "resumed").unwrap().unwrap();
    assert_eq!(
        expected
            .iter()
            .map(|record| record.payload[0])
            .collect::<Vec<_>>(),
        [1, 2, 3]
    );

    let cold = cold::Fixture::new();
    let path = cold.path();
    let store = SqliteStore::open(&path).unwrap();
    let pending = provision(&store);
    drop(store);
    let run = |abort| {
        let mut command = Command::new(env::current_exe().unwrap());
        command
            .args(["--exact", "resume_child", "--ignored", "--nocapture"])
            .env("PIGIRON_COMPARTMENT_RESTART_PATH", &path)
            .env_remove("PIGIRON_COMPARTMENT_RESTART_ABORT");
        if abort {
            command.env("PIGIRON_COMPARTMENT_RESTART_ABORT", "1");
        }
        command.output().unwrap()
    };
    let failed = run(true);
    assert_eq!(failed.status.code(), Some(17), "{:?}", failed);
    let store = SqliteStore::open(&path).unwrap();
    assert_eq!(store.snapshot().unwrap().unwrap(), pending);
    assert!(store.batch(&pending, "resumed").unwrap().is_none());
    drop(store);
    let resumed = run(false);
    assert!(resumed.status.success(), "{:?}", resumed);
    assert!(String::from_utf8(resumed.stdout)
        .unwrap()
        .contains(&format!("RESUME_FUEL {fuel}\n")));
    let store = SqliteStore::open(path).unwrap();
    assert_eq!(store.snapshot().unwrap().unwrap(), head);
    assert_eq!(store.batch(&head, "resumed").unwrap().unwrap(), expected);
}
