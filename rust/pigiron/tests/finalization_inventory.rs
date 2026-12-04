//! Compare exact-view finalization inventory against ordinary native Script state.
#![forbid(unsafe_code)]
#![cfg(all(
    feature = "native-sqlite",
    feature = "gc-queries",
    not(target_arch = "wasm32")
))]

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{
        finalization_inventory::{
            advancing_budget, Budget, FinalizationInventorySource, InventoryCursor, InventoryResult,
        },
        MemoryStore, NextHead, PointKey, Publication, Space, Store, StoreErrorKind, StoreGroup,
        FINALIZATION_CELLS_FORMAT,
    },
    vm::{create_finalization_cells_compartment, run_delivery, DeliveryProgress},
};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const PROFILE: ScriptProfile = ScriptProfile::FinalizationRegistry68;
const COMPARTMENT: u64 = 1;
const FUEL: u64 = 1_000_000;
const ADVANCE: Budget = Budget {
    record_operations: 256,
    logical_bytes: 1_048_576,
};

const SEED: &str = r#"
    let cleanupCalls = 0;
    const target = {};
    const token = {};
    let targetRoot = target;
    const held = { target, [Symbol.iterator]: token };
    const owner = new FinalizationRegistry(value => { cleanupCalls++; return value; });
    owner.register(target, held, token);
    owner.register(target, held, token);
    owner.register(Symbol.iterator, undefined);
    const weakMap = new WeakMap();
    weakMap.set(target, held);
    const weakSet = new WeakSet();
    weakSet.add(target);
    const set = new Set();
    set.add(target);
    set.add(held);
    const pending = new Promise(resolve => { held.resolve = resolve; });
"#;
const EDIT: &str = r#"
    targetRoot = undefined;
    owner.unregister(token);
    weakMap.delete(target);
    weakSet.delete(target);
    set.delete(target);
    held.value = 42;
"#;
const DISCARDED: &str = r#"
    owner.register(target, { discarded: true }, token);
    weakMap.set(target, token);
    set.add(token);
    while (true) {}
"#;

fn setup(group: &mut impl StoreGroup) {
    create_finalization_cells_compartment(group, COMPARTMENT, &[]).unwrap();
    for script in [SEED, EDIT, DISCARDED] {
        let artifact = compile_artifact_for_profile(script, PROFILE).unwrap();
        install_for_profile(group, COMPARTMENT, &artifact, PROFILE).unwrap();
    }
    run(group, SEED);
}

fn run(group: &mut impl StoreGroup, script: &str) {
    assert!(matches!(
        run_delivery(group, COMPARTMENT, script, FUEL).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
}

fn run_discarded(group: &mut impl StoreGroup) {
    let result = run_delivery(group, COMPARTMENT, DISCARDED, FUEL).unwrap();
    assert!(
        matches!(result, DeliveryProgress::FuelExhausted { .. }),
        "{result:?}"
    );
}

fn publish(group: impl StoreGroup, revision: &str) {
    let outcome = group.commit(
        NextHead {
            revision: revision.into(),
            format_version: FINALIZATION_CELLS_FORMAT.into(),
            consumer: Vec::new(),
        },
        &[],
    );
    assert!(matches!(outcome, Publication::Committed(_)), "{outcome:?}");
}

fn read_inventory(source: impl FinalizationInventorySource) -> Vec<(PointKey, Vec<u8>)> {
    let mut rows = Vec::<(PointKey, Vec<u8>)>::new();
    let mut previous: Option<InventoryCursor> = None;
    loop {
        let step = source.next_point(previous.as_ref(), ADVANCE);
        assert!(step.work.record_operations <= ADVANCE.record_operations);
        assert!(step.work.logical_bytes <= ADVANCE.logical_bytes);
        match step.outcome.unwrap() {
            InventoryResult::Point { cursor, value } => {
                let key = cursor.key();
                if let Some((last, _)) = rows.last() {
                    assert!(last < key, "unordered successor: {last:?}, {key:?}");
                }
                rows.push((key.clone(), value));
                previous = Some(cursor);
            }
            InventoryResult::Exhausted => return rows,
            InventoryResult::Deferred => panic!("fixture successor did not fit allowance"),
        }
    }
}

fn first_point(source: impl FinalizationInventorySource) -> InventoryCursor {
    let step = source.next_point(None, ADVANCE);
    let InventoryResult::Point { cursor, .. } = step.outcome.unwrap() else {
        panic!("nonempty fixture must produce a first point");
    };
    cursor
}

fn assert_deferred_retry(source: impl FinalizationInventorySource) {
    let step = source.next_point(None, ADVANCE);
    let InventoryResult::Point {
        cursor: first,
        value: first_value,
    } = step.outcome.unwrap()
    else {
        panic!("nonempty fixture must produce a first point");
    };
    let no_operations = Budget {
        record_operations: 0,
        logical_bytes: ADVANCE.logical_bytes,
    };
    let step = source.next_point(Some(&first), no_operations);
    assert!(matches!(step.outcome.unwrap(), InventoryResult::Deferred));
    assert_eq!(step.work.record_operations, 0);

    let no_bytes = Budget {
        record_operations: ADVANCE.record_operations,
        logical_bytes: 0,
    };
    let step = source.next_point(Some(&first), no_bytes);
    assert!(matches!(step.outcome.unwrap(), InventoryResult::Deferred));
    assert!(step.work.record_operations <= no_bytes.record_operations);
    assert_eq!(step.work.logical_bytes, 0);

    let short = Budget {
        record_operations: 1,
        logical_bytes: 1,
    };
    let step = source.next_point(Some(&first), short);
    assert!(matches!(step.outcome.unwrap(), InventoryResult::Deferred));
    assert!(step.work.record_operations <= short.record_operations);
    assert!(step.work.logical_bytes <= short.logical_bytes);

    let step = source.next_point(Some(&first), ADVANCE);
    let InventoryResult::Point { cursor, value } = step.outcome.unwrap() else {
        panic!("retry must return the successor after the unmodified first cursor");
    };
    assert!(cursor.key() > first.key());
    let step = source.next_point(None, ADVANCE);
    let InventoryResult::Point {
        cursor: restarted,
        value: restarted_value,
    } = step.outcome.unwrap()
    else {
        panic!("restarting must reproduce the first point");
    };
    assert_eq!(restarted.key(), first.key());
    assert_eq!(restarted_value, first_value);

    let step = source.next_point(Some(&restarted), ADVANCE);
    let InventoryResult::Point {
        cursor: retried_successor,
        value: retried_value,
    } = step.outcome.unwrap()
    else {
        panic!("restart must reproduce the exact second point");
    };
    assert_eq!(retried_successor.key(), cursor.key());
    assert_eq!(retried_value, value);
}

fn assert_stale(source: impl FinalizationInventorySource, cursor: &InventoryCursor) {
    let step = source.next_point(Some(cursor), ADVANCE);
    assert_eq!(step.outcome.err().unwrap().kind, StoreErrorKind::Stale);
}

fn count_heap_family(rows: &[(PointKey, Vec<u8>)], prefix: u8) -> usize {
    rows.iter()
        .filter(|(key, _)| key.space == Space::Heap && key.key.first() == Some(&prefix))
        .count()
}

#[test]
fn native_inventory_matches_across_backend_publication_and_delivery_boundaries() {
    let fixture = cold::Fixture::new();
    let path = fixture.path();
    let sqlite = SqliteStore::open_finalization_cells(&path).unwrap();
    let memory = MemoryStore::new();
    let mut sql_group = sqlite.begin(None).unwrap();
    let mut mem_group = memory.begin(None).unwrap();
    setup(&mut sql_group);
    setup(&mut mem_group);

    let seeded = read_inventory(mem_group.finalization_inventory().unwrap());
    // Compute a sufficient grant independently from the materialized logical
    // image and exercise it against the partitioned physical representation.
    let key_bound = seeded.iter().map(|(key, _)| key.key.len()).max().unwrap() as u64;
    let body_bound = seeded.iter().map(|(_, value)| value.len()).max().unwrap() as u64;
    let grant = advancing_budget(key_bound, body_bound).unwrap();
    assert_eq!(advancing_budget(u64::MAX, 0), None);
    assert_eq!(advancing_budget(0, u64::MAX), None);
    for source in [
        &mem_group.finalization_inventory().unwrap() as &dyn FinalizationInventorySource,
        &sql_group.finalization_inventory().unwrap(),
    ] {
        let mut previous = None;
        for (key, body) in &seeded {
            let step = source.next_point(previous.as_ref(), grant);
            let InventoryResult::Point { cursor, value } = step.outcome.unwrap() else {
                panic!("advancing grant did not reach {key:?}");
            };
            assert_eq!(cursor.key(), key);
            assert_eq!(&value, body);
            previous = Some(cursor);
        }
        assert!(matches!(
            source.next_point(previous.as_ref(), grant).outcome.unwrap(),
            InventoryResult::Exhausted
        ));
    }
    assert_eq!(
        seeded,
        read_inventory(sql_group.finalization_inventory().unwrap())
    );
    for space in [
        Space::Root,
        Space::Code,
        Space::Execution,
        Space::Allocation,
    ] {
        assert!(
            seeded.iter().any(|(key, _)| key.space == space),
            "{space:?}"
        );
    }
    assert!(
        count_heap_family(&seeded, 0x1a) > 0,
        "fixture needs Set masks"
    );
    assert_eq!(count_heap_family(&seeded, 0x1f), 1);
    assert_eq!(count_heap_family(&seeded, 0x20), 3);
    assert_eq!(count_heap_family(&seeded, 0x21), 3);
    assert_eq!(count_heap_family(&seeded, 0x22), 2);
    assert_deferred_retry(sql_group.finalization_inventory().unwrap());
    assert_deferred_retry(mem_group.finalization_inventory().unwrap());

    let sql_seed_cursor = first_point(sql_group.finalization_inventory().unwrap());
    let mem_seed_cursor = first_point(mem_group.finalization_inventory().unwrap());
    assert_stale(
        sql_group.finalization_inventory().unwrap(),
        &sql_seed_cursor,
    );
    assert_stale(
        mem_group.finalization_inventory().unwrap(),
        &mem_seed_cursor,
    );
    assert_stale(
        sql_group.finalization_inventory().unwrap(),
        &mem_seed_cursor,
    );
    assert_stale(
        mem_group.finalization_inventory().unwrap(),
        &sql_seed_cursor,
    );
    publish(sql_group, "seed");
    publish(mem_group, "seed");

    drop(sqlite);
    {
        let reader = rusqlite::Connection::open(&path).unwrap();
        let packs: u64 = reader
            .query_row("SELECT count(*) FROM pigiron_set_mask_pack", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert!(packs > 0, "fixture needs a physical mask pack");
    }
    let sqlite = SqliteStore::open_finalization_cells(&path).unwrap();
    let mut sql_group = sqlite.begin(Some("seed")).unwrap();
    let mut mem_group = memory.begin(Some("seed")).unwrap();
    assert_stale(
        sql_group.finalization_inventory().unwrap(),
        &sql_seed_cursor,
    );
    assert_stale(
        mem_group.finalization_inventory().unwrap(),
        &mem_seed_cursor,
    );
    assert_eq!(
        seeded,
        read_inventory(sql_group.finalization_inventory().unwrap())
    );
    assert_eq!(
        seeded,
        read_inventory(mem_group.finalization_inventory().unwrap())
    );

    let sql_before_edit = first_point(sql_group.finalization_inventory().unwrap());
    let mem_before_edit = first_point(mem_group.finalization_inventory().unwrap());
    run(&mut sql_group, EDIT);
    run(&mut mem_group, EDIT);
    assert_stale(
        sql_group.finalization_inventory().unwrap(),
        &sql_before_edit,
    );
    assert_stale(
        mem_group.finalization_inventory().unwrap(),
        &mem_before_edit,
    );
    let edited = read_inventory(mem_group.finalization_inventory().unwrap());
    assert_eq!(
        edited,
        read_inventory(sql_group.finalization_inventory().unwrap())
    );
    assert_ne!(edited, seeded);
    assert_eq!(count_heap_family(&edited, 0x20), 1);
    assert_eq!(count_heap_family(&edited, 0x21), 1);
    assert_eq!(count_heap_family(&edited, 0x22), 0);

    run_discarded(&mut sql_group);
    run_discarded(&mut mem_group);
    assert_eq!(
        edited,
        read_inventory(sql_group.finalization_inventory().unwrap())
    );
    assert_eq!(
        edited,
        read_inventory(mem_group.finalization_inventory().unwrap())
    );
    publish(sql_group, "edited");
    publish(mem_group, "edited");

    let sql_group = sqlite.begin(Some("edited")).unwrap();
    let mem_group = memory.begin(Some("edited")).unwrap();
    assert_eq!(
        edited,
        read_inventory(sql_group.finalization_inventory().unwrap())
    );
    assert_eq!(
        edited,
        read_inventory(mem_group.finalization_inventory().unwrap())
    );
}

// FINREACH-COVERAGE-1. This oracle only accepts the known, guest-written
// fixture. It is deliberately independent of the native marking algorithm.
fn witness_membership(source: impl FinalizationInventorySource) -> Vec<bool> {
    use pigiron::store::finalization_inventory::{
        local_references,
        LocalFact::*,
        LocalNode::{self, Object},
    };
    use std::collections::{BTreeMap, BTreeSet};

    let mut facts = Vec::new();
    for (key, value) in read_inventory(source) {
        let Some(local) = local_references(&key, &value).unwrap() else {
            panic!("unclassified witness point {key:?}");
        };
        facts.extend(local);
    }
    let mut live = BTreeSet::<LocalNode>::new();
    let mut targets = BTreeMap::new();
    let mut collections = BTreeMap::new();
    for fact in &facts {
        match *fact {
            Root(node) => {
                live.insert(node);
            }
            Registration {
                owner,
                cell,
                target,
                ..
            } => {
                assert!(targets.insert(cell, (owner, target)).is_none());
            }
            Collection { owner, first, .. } => {
                collections.insert(owner, first);
            }
            _ => {}
        }
    }
    loop {
        let count = live.len();
        for fact in &facts {
            match *fact {
                Strong(owner, target) if live.contains(&owner) => {
                    live.insert(target);
                }
                WeakMap { owner, key, value }
                    if live.contains(&Object(owner)) && live.contains(&key) =>
                {
                    live.extend(value);
                }
                Held { owner, cell, value } if live.contains(&Object(owner)) => {
                    assert_eq!(targets[&cell].0, owner);
                    live.insert(value);
                }
                Entry {
                    owner,
                    generation,
                    key,
                    value,
                    ..
                } if live.contains(&Object(owner)) && collections[&owner] == generation => {
                    live.extend(key);
                    live.extend(value);
                }
                _ => {}
            }
        }
        if live.len() == count {
            break;
        }
    }
    targets
        .values()
        .map(|(owner, target)| {
            assert!(live.contains(&Object(*owner)));
            live.contains(target)
        })
        .collect()
}

#[test]
fn a_sealed_edit_changes_guarded_paths_without_reviving_retired_entries() {
    const CREATE: &str = r#"
        const registry = new FinalizationRegistry(() => {});
        const weak = new WeakMap();
        const members = new WeakSet();
        const map = new Map();
        const set = new Set();
        let root = {};
        let second = {};
        let final = {};
        let cycle = {};
        let captured = {};
        let held = {};
        let saved = (x => () => x)(captured);
        registry.register(root, undefined, root);
        registry.register(second, undefined);
        registry.register(final, undefined);
        registry.register(cycle, undefined);
        registry.register(captured, undefined);
        registry.register(held, undefined);
        registry.register({}, { link: held });
        weak.set(root, second);
        weak.set(second, final);
        weak.set(cycle, { back: cycle });
        members.add(cycle);
        map.set(second, final);
        set.add(cycle);
        map.clear();
        set.clear();
        second = final = cycle = captured = held = undefined;
    "#;
    const DROP_ROOTS: &str = "root = saved = undefined;";
    let fixture = cold::Fixture::new();
    let sql = SqliteStore::open_finalization_cells(fixture.path()).unwrap();
    let mem = MemoryStore::new();
    let mut a = mem.begin(None).unwrap();
    let mut b = sql.begin(None).unwrap();
    fn seed_witness(group: &mut impl StoreGroup) {
        create_finalization_cells_compartment(group, COMPARTMENT, &[]).unwrap();
        for script in [CREATE, DROP_ROOTS] {
            let artifact = compile_artifact_for_profile(script, PROFILE).unwrap();
            install_for_profile(group, COMPARTMENT, &artifact, PROFILE).unwrap();
        }
        run(group, CREATE);
    }
    seed_witness(&mut a);
    seed_witness(&mut b);
    let before = [true, true, true, false, true, true, false];
    assert_eq!(
        witness_membership(a.finalization_inventory().unwrap()),
        before
    );
    assert_eq!(
        witness_membership(b.finalization_inventory().unwrap()),
        before
    );
    publish(a, "base");
    publish(b, "base");
    let mut a = mem.begin(Some("base")).unwrap();
    let mut b = sql.begin(Some("base")).unwrap();
    run(&mut a, DROP_ROOTS);
    run(&mut b, DROP_ROOTS);
    let after = [false, false, false, false, false, true, false];
    assert_eq!(
        witness_membership(a.finalization_inventory().unwrap()),
        after
    );
    assert_eq!(
        witness_membership(b.finalization_inventory().unwrap()),
        after
    );
    a.discard().unwrap();
    b.discard().unwrap();
    let a = mem.begin(Some("base")).unwrap();
    let b = sql.begin(Some("base")).unwrap();
    assert_eq!(
        witness_membership(a.finalization_inventory().unwrap()),
        before
    );
    assert_eq!(
        witness_membership(b.finalization_inventory().unwrap()),
        before
    );
}
