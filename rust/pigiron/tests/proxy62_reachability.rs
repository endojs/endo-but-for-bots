//! Independent, read-only graph witness for a closed Profile 62 fixture.
#![forbid(unsafe_code)]
#![cfg(all(
    feature = "native-sqlite",
    feature = "browser-cli",
    feature = "conformance-cli",
    not(target_arch = "wasm32")
))]

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use pigiron::{
    heap::Value,
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::{InventoryBudget, InventorySourceId, SqliteStore, SqliteWork},
    store::{Head, NextHead, PointKey, Publication, Space, StoreErrorKind, StoreGroup},
    vm::{
        create_proxy_compartment, evaluate, initialize_consumer_for_profile, open_consumer,
        DeliveryProgress, Evaluation, Lineage,
    },
};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const PROFILE: ScriptProfile = ScriptProfile::Proxy62;
const ENROLLMENT: Lineage = Lineage::new([0x34; 32]);
const LINEAGE: &str = "3434343434343434343434343434343434343434343434343434343434343434";
const GLOBAL_ROOTS: [&str; 4] = ["revokeRoot", "proxyRoot", "targetRoot", "handlerRoot"];
const LIVE: &str = "proxyRoot.x === 7;";
const REVOKE: &str = "revokeRoot(); revokeRoot() === undefined;";
const REVOKED: &str = r#"
    (() => {
        try { proxyRoot.x; } catch (error) { return error instanceof TypeError; }
        return false;
    })();
"#;

type Identity = [u8; 8];
type Points = BTreeMap<PointKey, Vec<u8>>;

#[derive(Debug, PartialEq, Eq)]
enum Edge {
    Public(Identity),
    Target(Identity),
    Handler(Identity),
    Revokes(Identity),
}

impl Edge {
    fn destination(&self) -> Identity {
        match self {
            Self::Public(id) | Self::Target(id) | Self::Handler(id) | Self::Revokes(id) => *id,
        }
    }
}

fn heap_key(tag: u8, owner: Identity, name: &str) -> PointKey {
    PointKey {
        space: Space::Heap,
        key: [&[tag][..], &owner]
            .into_iter()
            .flatten()
            .copied()
            .chain(name.encode_utf16().flat_map(u16::to_be_bytes))
            .collect(),
    }
}

fn identity(bytes: &[u8]) -> Identity {
    let id = Identity::try_from(bytes).unwrap();
    assert_ne!(id, [0; 8]);
    id
}

fn object(value: &[u8]) -> Identity {
    assert_eq!(value[0], 6);
    identity(&value[1..])
}

// Decode the exact fixture shapes from the wire contract, independently of
// the runtime and transfer Proxy decoders. All endpoint Values here are heap
// objects. A new header or endpoint kind must be added explicitly.
fn internal_edges(header: &[u8]) -> Vec<Edge> {
    match header {
        [1] | [0x23, 0, 0] | [0x24, 0] => vec![],
        [0x23, 0, 1, 9, links @ ..] if links.len() == 19 => {
            let (target, handler) = links.split_at(9);
            assert_eq!(handler[0], 9);
            vec![
                Edge::Target(object(target)),
                Edge::Handler(object(&handler[1..])),
            ]
        }
        [0x24, 1, proxy @ ..] => vec![Edge::Revokes(identity(proxy))],
        _ => panic!("unexpected fixture header {header:?}"),
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Projection {
    records: Points,
    roots: BTreeMap<&'static str, Identity>,
    edges: BTreeMap<Identity, Vec<Edge>>,
}

fn project(mut read: impl FnMut(&PointKey) -> Option<Vec<u8>>) -> Projection {
    let mut records = Points::new();
    let mut get = |key| {
        let bytes = read(&key)?;
        assert!(records.insert(key, bytes.clone()).is_none());
        Some(bytes)
    };
    let global = identity(
        &get(PointKey {
            space: Space::Root,
            key: [&b"script-global/"[..], &1u64.to_be_bytes()].concat(),
        })
        .unwrap(),
    );
    let roots: BTreeMap<_, _> = GLOBAL_ROOTS
        .into_iter()
        .filter_map(|name| get(heap_key(2, global, name)).map(|value| (name, object(&value))))
        .collect();

    let mut pending: VecDeque<_> = roots.values().copied().collect();
    let mut edges = BTreeMap::new();
    while let Some(id) = pending.pop_front() {
        if edges.contains_key(&id) {
            continue;
        }
        let header = get(heap_key(1, id, "")).unwrap();
        let mut outgoing = internal_edges(&header);
        if header[0] == 0x24 {
            // These are independently stored ordinary wrapper edges. Its built-in
            // name and length are scalars and the other fixture nodes have only
            // scalar properties and intrinsic default prototypes.
            outgoing.push(Edge::Public(object(&get(heap_key(2, id, "held")).unwrap())));
            outgoing.push(Edge::Public(object(&get(heap_key(7, id, "")).unwrap())));
        }
        pending.extend(outgoing.iter().map(Edge::destination));
        edges.insert(id, outgoing);
    }
    Projection {
        records,
        roots,
        edges,
    }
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

fn run(group: &mut impl StoreGroup, script: &str) {
    let result = evaluate(group, 1, script, 1_000_000).unwrap();
    match result {
        (DeliveryProgress::Quiescent { .. }, Some(Evaluation::Completed(Value::Bool(true)))) => {}
        _ => panic!("unexpected delivery result {result:?}"),
    }
}

fn seed(fixture: &cold::Fixture, enrolled: bool, retained: &[&str], noise: usize) {
    let store = SqliteStore::open(fixture.path()).unwrap();
    let mut group = store.begin(None).unwrap();
    if enrolled {
        initialize_consumer_for_profile(&mut group, ENROLLMENT, PROFILE).unwrap();
    }
    create_proxy_compartment(&mut group, 1, &[]).unwrap();
    let seed = format!(
        r#"
        (() => {{
            const target = {{x: 7}};
            const handler = {{}};
            const pair = Proxy.revocable(target, handler);
            pair.revoke.held = {{}};
            Reflect.setPrototypeOf(pair.revoke, {{}});
            globalThis.revokeRoot = pair.revoke;
            {}
            for (let i = 0; i < {noise}; i++) {{ ({{unused: i}}); }}
        }})();
        true;
    "#,
        retained
            .iter()
            .map(|name| match *name {
                "proxyRoot" => "globalThis.proxyRoot = pair.proxy;",
                "targetRoot" => "globalThis.targetRoot = target;",
                "handlerRoot" => "globalThis.handlerRoot = handler;",
                _ => panic!("unexpected root {name}"),
            })
            .collect::<Vec<_>>()
            .join("\n")
    );
    for script in [&seed, LIVE, REVOKE, REVOKED] {
        let artifact = compile_artifact_for_profile(script, PROFILE).unwrap();
        install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    }
    run(&mut group, &seed);
    publish(
        group,
        if enrolled {
            "consumer-live"
        } else {
            "base-live"
        },
    );
}

fn open_group<'a>(store: &'a SqliteStore, head: &Head, enrolled: bool) -> impl StoreGroup + 'a {
    if enrolled {
        open_consumer(store, head, ENROLLMENT).unwrap()
    } else {
        store.begin(Some(&head.revision)).unwrap()
    }
}

fn measure(before: SqliteWork, after: SqliteWork) -> (u64, u64, u64) {
    assert_eq!(before.written_records, after.written_records);
    assert_eq!(before.written_bytes, after.written_bytes);
    assert_eq!(before.fullscan_steps, after.fullscan_steps);
    (
        after.read_records - before.read_records,
        after.read_bytes - before.read_bytes,
        after.vm_steps - before.vm_steps,
    )
}

fn cold_projection(fixture: &cold::Fixture) -> (Head, Projection, (u64, u64, u64)) {
    let store = SqliteStore::open(fixture.path()).unwrap();
    let head = store.snapshot().unwrap().unwrap();
    let projection = project(|key| {
        store
            .read(&head, std::slice::from_ref(key))
            .unwrap()
            .pop()
            .unwrap()
    });
    let work = measure(SqliteWork::default(), store.work());
    assert!(work.0 > 0 && work.0 < 200, "{work:?}");
    assert_eq!(store.snapshot().unwrap().unwrap(), head);
    (head, projection, work)
}

fn inventory(fixture: &cold::Fixture, head: &Head) -> Points {
    let store = SqliteStore::open(fixture.path()).unwrap();
    let step = store.logical_inventory_next(
        head,
        InventorySourceId([1; 32]),
        None,
        InventoryBudget {
            record_operations: 12,
            logical_bytes: 512 * 1024,
        },
    );
    assert!(matches!(step.progress, Err(error) if error.kind == StoreErrorKind::UnsupportedFormat));
    // Typed transfer's committed logical inventory is the independent bulk
    // observation. It is intentionally outside the measured cold paths.
    store.export_transfer(LINEAGE).unwrap().to_json()["points"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|row| {
            let space = match row[0][0].as_u64().unwrap() {
                0 => Space::Root,
                1 => Space::Heap,
                _ => return None,
            };
            Some((
                PointKey {
                    space,
                    key: serde_json::from_value(row[0][1].clone()).unwrap(),
                },
                serde_json::from_value(row[1].clone()).unwrap(),
            ))
        })
        .collect()
}

fn assert_reachable(fixture: &cold::Fixture, enrolled: bool, retained: &[&str]) {
    let (head, live, _) = cold_projection(fixture);
    let inventory_live = inventory(fixture, &head);
    assert_eq!(live, project(|key| inventory_live.get(key).cloned()));
    let revoker = live.roots["revokeRoot"];
    let [Edge::Revokes(proxy), Edge::Public(held), Edge::Public(prototype)] =
        live.edges[&revoker].as_slice()
    else {
        panic!("incorrect revoker edges")
    };
    let [Edge::Target(target), Edge::Handler(handler)] = live.edges[proxy].as_slice() else {
        panic!("incorrect Proxy edges")
    };
    assert_eq!(live.edges.len(), 6);

    let store = SqliteStore::open(fixture.path()).unwrap();
    let mut group = open_group(&store, &head, enrolled);
    if retained.contains(&"proxyRoot") {
        run(&mut group, LIVE);
    }
    run(&mut group, REVOKE);
    publish(
        group,
        if enrolled {
            "consumer-revoked"
        } else {
            "base-revoked"
        },
    );

    let (head, revoked, _) = cold_projection(fixture);
    let inventory_revoked = inventory(fixture, &head);
    assert_eq!(revoked, project(|key| inventory_revoked.get(key).cloned()));
    assert_eq!(revoked.roots, live.roots);
    assert_eq!(
        revoked.edges[&revoker],
        [Edge::Public(*held), Edge::Public(*prototype)]
    );
    let mut expected = BTreeSet::from([revoker, *held, *prototype]);
    for (name, id) in [
        ("proxyRoot", proxy),
        ("targetRoot", target),
        ("handlerRoot", handler),
    ] {
        if retained.contains(&name) {
            assert_eq!(revoked.roots[name], *id);
            expected.insert(*id);
        }
    }
    assert_eq!(
        revoked.edges.keys().copied().collect::<BTreeSet<_>>(),
        expected
    );
    for id in [proxy, target, handler, held, prototype] {
        let key = heap_key(1, *id, "");
        assert!(inventory_live.contains_key(&key));
        assert_eq!(
            inventory_revoked[&key],
            if id == proxy {
                &[0x23, 0, 0][..]
            } else {
                &inventory_live[&key]
            }
        );
    }
    assert_eq!(inventory_revoked[&heap_key(1, revoker, "")], [0x24, 0]);
    if retained.contains(&"proxyRoot") {
        let mut group = open_group(&store, &head, enrolled);
        run(&mut group, REVOKED);
        group.discard().unwrap();
    }
}

#[test]
fn proxy62_logical_reachability_tracks_wrapper_and_internal_edge_cuts() {
    for enrolled in [false, true] {
        for retained in [&[][..], &["targetRoot"], &["handlerRoot"], &["proxyRoot"]] {
            let fixture = cold::Fixture::new();
            seed(&fixture, enrolled, retained, 1);
            assert_reachable(&fixture, enrolled, retained);
        }
    }
}

#[test]
fn proxy62_cold_projection_and_guest_demand_ignore_unreachable_growth() {
    for enrolled in [false, true] {
        let mut observations = Vec::new();
        for noise in [1, 512] {
            let fixture = cold::Fixture::new();
            seed(&fixture, enrolled, &["proxyRoot"], noise);
            let (head, _, projection_work) = cold_projection(&fixture);
            let store = SqliteStore::open(fixture.path()).unwrap();
            let mut group = open_group(&store, &head, enrolled);
            run(&mut group, LIVE);
            let demand_work = measure(SqliteWork::default(), store.work());
            assert!(demand_work.0 > 0 && demand_work.0 < 200, "{demand_work:?}");
            let physical_headers = inventory(&fixture, &head)
                .keys()
                .filter(|key| key.space == Space::Heap && key.key[0] == 1)
                .count();
            run(&mut group, REVOKE);
            publish(group, "cold-revoked");
            let (_, revoked, revoked_work) = cold_projection(&fixture);
            assert!(revoked.edges[&revoked.roots["proxyRoot"]].is_empty());
            observations.push((projection_work, demand_work, revoked_work, physical_headers));
        }
        let [small, large] = observations.as_slice() else {
            unreachable!()
        };
        eprintln!("enrolled={enrolled} small={small:?} large={large:?}");
        assert_eq!(small.0, large.0);
        assert_eq!(small.1, large.1);
        assert_eq!(small.2, large.2);
        assert!(large.3 >= small.3 + 511);
    }
}
