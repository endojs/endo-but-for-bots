//! Paired memory and SQLite tests of the private diagnostic marker.
use crate::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::{layout_tests, SqliteStore},
    store::{
        finalization_inventory::{
            trace, Budget, FinalizationInventorySource, InventoryReader, InventoryResult,
        },
        MemoryStore, NextHead, Publication, Store, StoreGroup, FINALIZATION_CELLS_FORMAT,
    },
    vm::{create_finalization_cells_compartment, run_delivery, DeliveryProgress},
};

const PROFILE: ScriptProfile = ScriptProfile::FinalizationRegistry68;
const COMPARTMENT: u64 = 1;
// Allow the ordinary fixture work plus the profile's one credit per
// started 64 bytes for the largest sparse backing allocation.
const FUEL: u64 = 1_000_000 + (100 * 1024 * 1024 / 64);
// The guest fixtures use keys below 256 bytes and artifacts below 1 MiB.
// These bounds are fixture allowances, independent of the engine's limits.
fn read_grant() -> Budget {
    crate::store::finalization_inventory::advancing_budget(256, 1 << 20).unwrap()
}

fn directory_grant() -> Budget {
    crate::store::finalization_inventory::directory_budget(256, 1 << 20).unwrap()
}

fn seed(group: &mut impl StoreGroup, create: &str, edit: &str) {
    create_finalization_cells_compartment(group, COMPARTMENT, &[]).unwrap();
    for script in [create, edit] {
        let artifact = compile_artifact_for_profile(script, PROFILE).unwrap();
        install_for_profile(group, COMPARTMENT, &artifact, PROFILE).unwrap();
    }
    run(group, create);
}

fn run(group: &mut impl StoreGroup, script: &str) {
    let progress = run_delivery(group, COMPARTMENT, script, FUEL).unwrap();
    assert!(
        matches!(progress, DeliveryProgress::Quiescent { .. }),
        "{progress:?} for {script}"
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

// FINREACH-COVERAGE-1. This oracle only accepts the known, guest-written
// fixture. It is deliberately independent of the native marking algorithm.
fn compare_markers(source: impl InventoryReader) -> Vec<(bool, bool)> {
    use crate::store::finalization_inventory::{
        local_references,
        LocalFact::*,
        LocalNode::{self, Object},
    };
    use std::collections::{BTreeMap, BTreeSet};

    let marked = trace::witnesses(&source, directory_grant()).unwrap();
    let mut facts = Vec::new();
    let mut after = None;
    loop {
        let budget = read_grant();
        let step = source.next_point(after.as_ref(), budget);
        assert!(step.work.record_operations <= budget.record_operations);
        assert!(step.work.logical_bytes <= budget.logical_bytes);
        match step.outcome.unwrap() {
            InventoryResult::Point { cursor, value } => {
                let local = local_references(cursor.key(), &value)
                    .unwrap()
                    .unwrap_or_else(|| panic!("unclassified witness point {:?}", cursor.key()));
                facts.extend(local);
                after = Some(cursor);
            }
            InventoryResult::Exhausted => break,
            InventoryResult::Deferred => panic!("fixture exceeded grant"),
        }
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
                if matches!(
                    target,
                    LocalNode::Intrinsic(_) | LocalNode::WellKnownSymbol(_)
                ) {
                    live.insert(target);
                }
                assert!(targets.insert(cell, (owner, target)).is_none());
            }
            WeakMap { key: node, .. } | WeakSet { key: node, .. }
                if matches!(
                    node,
                    LocalNode::WellKnownSymbol(_) | LocalNode::Intrinsic(_)
                ) =>
            {
                live.insert(node);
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
    let expected: Vec<_> = targets
        .values()
        .map(|(owner, target)| (live.contains(&Object(*owner)), live.contains(target)))
        .collect();
    assert_eq!(marked, expected);
    expected
}

fn witness_membership(source: impl InventoryReader) -> Vec<bool> {
    compare_markers(source)
        .into_iter()
        .map(|(owner, target)| {
            assert!(owner);
            target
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
    const DROP: &str = "root = saved = undefined;";
    let fixture = layout_tests::Fixture::new();
    let sql = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
    let mem = MemoryStore::new();
    let mut a = mem.begin(None).unwrap();
    let mut b = sql.begin(None).unwrap();
    seed(&mut a, CREATE, DROP);
    seed(&mut b, CREATE, DROP);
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
    run(&mut a, DROP);
    run(&mut b, DROP);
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

#[test]
fn suspended_function_and_reaction_keep_distinct_captures_across_reopen() {
    const CREATE: &str = r#"
        const registry = new FinalizationRegistry(() => {});
        async function wait(x) { await new Promise(() => {}); return x; }
        let suspended = {};
        let captured = {};
        let fulfilled = {};
        let orphan = {};
        registry.register(suspended, undefined);
        registry.register(captured, undefined);
        registry.register(fulfilled, undefined);
        registry.register(orphan, undefined);
        wait(suspended);
        let pending = new Promise(() => {});
        pending.then((x => () => x)(captured));
        let settled = Promise.resolve(fulfilled);
        new Promise(() => {}).then((x => () => x)(orphan));
        suspended = captured = fulfilled = orphan = undefined;
    "#;
    const DROP: &str = "pending = settled = undefined;";
    let fixture = layout_tests::Fixture::new();
    let mem = MemoryStore::new();
    {
        let sql = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
        let mut a = mem.begin(None).unwrap();
        let mut b = sql.begin(None).unwrap();
        seed(&mut a, CREATE, DROP);
        seed(&mut b, CREATE, DROP);
        publish(a, "pending");
        publish(b, "pending");
    }
    let sql = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
    let mut a = mem.begin(Some("pending")).unwrap();
    let mut b = sql.begin(Some("pending")).unwrap();
    let before = [true, true, true, false];
    assert_eq!(
        witness_membership(a.finalization_inventory().unwrap()),
        before
    );
    assert_eq!(
        witness_membership(b.finalization_inventory().unwrap()),
        before
    );
    run(&mut a, DROP);
    run(&mut b, DROP);
    let after = [true, false, false, false];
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
}

#[test]
fn a_conditionally_reached_registry_activates_its_held_path_only_while_live() {
    const CREATE: &str = r#"
        const observer = new FinalizationRegistry(() => {});
        const first = new WeakMap();
        const second = new WeakMap();
        let key = {};
        let next = {};
        let registry = new FinalizationRegistry(() => {});
        let held = {};
        let throughHeld = {};
        let deadOwnerValue = {};
        let deadOwner = new WeakMap();
        registry.register({}, { kept: held });
        observer.register(held, undefined);
        observer.register(throughHeld, undefined);
        observer.register(deadOwnerValue, undefined);
        observer.register(Symbol.iterator, undefined);
        observer.register(Symbol(), undefined);
        first.set(key, next);
        second.set(next, registry);
        first.set(held, throughHeld);
        deadOwner.set(Symbol.iterator, deadOwnerValue);
        next = registry = held = throughHeld = deadOwnerValue = deadOwner = undefined;
    "#;
    const DROP: &str = "key = undefined;";
    let fixture = layout_tests::Fixture::new();
    let mem = MemoryStore::new();
    let sql = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
    let mut a = mem.begin(None).unwrap();
    let mut b = sql.begin(None).unwrap();
    seed(&mut a, CREATE, DROP);
    seed(&mut b, CREATE, DROP);
    let before = [
        (true, false),
        (true, true),
        (true, true),
        (true, false),
        (true, true),
        (true, false),
    ];
    assert_eq!(compare_markers(a.finalization_inventory().unwrap()), before);
    assert_eq!(compare_markers(b.finalization_inventory().unwrap()), before);
    run(&mut a, DROP);
    run(&mut b, DROP);
    let after = [
        (false, false),
        (true, false),
        (true, false),
        (true, false),
        (true, true),
        (true, false),
    ];
    assert_eq!(compare_markers(a.finalization_inventory().unwrap()), after);
    assert_eq!(compare_markers(b.finalization_inventory().unwrap()), after);
    a.discard().unwrap();
    b.discard().unwrap();
}

#[test]
fn a_single_function_artifact_may_suspend_in_its_last_body() {
    const CREATE: &str = r#"
        const registry = new FinalizationRegistry(() => {});
        const pending = new Promise(() => {});
        let target = {};
        registry.register(target, undefined);
    "#;
    const SUSPEND: &str = r#"
        async function wait(x) { await pending; return x; }
        wait(target);
        target = undefined;
    "#;
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    seed(&mut group, CREATE, SUSPEND);
    run(&mut group, SUSPEND);
    assert_eq!(
        witness_membership(group.finalization_inventory().unwrap()),
        [true]
    );
    group.discard().unwrap();
}

#[test]
fn missing_held_companion_stops_both_borrowed_traces_before_marking() {
    use crate::heap::finalization_cells::HELD;
    use crate::store::{Change, PointKey, Space, StoreErrorKind};

    fn held_key(source: impl FinalizationInventorySource) -> PointKey {
        let mut after = None;
        loop {
            let InventoryResult::Point { cursor, .. } = source
                .next_point(after.as_ref(), read_grant())
                .outcome
                .unwrap()
            else {
                panic!("no held value in fixture");
            };
            if cursor.key().space == Space::Heap && cursor.key().key.first() == Some(&HELD) {
                return cursor.key().clone();
            }
            after = Some(cursor);
        }
    }

    const CREATE: &str = r#"
        const registry = new FinalizationRegistry(() => {});
        registry.register({}, {});
    "#;
    let fixture = layout_tests::Fixture::new();
    let mem = MemoryStore::new();
    let sql = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
    let mut a = mem.begin(None).unwrap();
    let mut b = sql.begin(None).unwrap();
    seed(&mut a, CREATE, "void 0;");
    seed(&mut b, CREATE, "void 0;");
    let key = held_key(a.finalization_inventory().unwrap());
    assert_eq!(held_key(b.finalization_inventory().unwrap()), key);
    publish(a, "intact");
    publish(b, "intact");
    let mut a = mem.begin(Some("intact")).unwrap();
    let mut b = sql.begin(Some("intact")).unwrap();
    let changes = [Change::Delete(key)];
    a.stage_group(&changes).unwrap();
    b.stage_group(&changes).unwrap();
    for err in [
        trace::witnesses(&a.finalization_inventory().unwrap(), directory_grant()).unwrap_err(),
        trace::witnesses(&b.finalization_inventory().unwrap(), directory_grant()).unwrap_err(),
    ] {
        assert_eq!(err.kind, StoreErrorKind::Corrupt);
        assert!(err.diagnostic.contains("held value"), "{err}");
    }
    a.discard().unwrap();
    b.discard().unwrap();
    let a = mem.begin(Some("intact")).unwrap();
    let b = sql.begin(Some("intact")).unwrap();
    assert_eq!(
        witness_membership(a.finalization_inventory().unwrap()),
        [false]
    );
    assert_eq!(
        witness_membership(b.finalization_inventory().unwrap()),
        [false]
    );
}

#[test]
fn finally_captures_and_partial_combinators_retain_only_live_inputs() {
    const CREATE: &str = r#"
        const registry = new FinalizationRegistry(() => {});
        let pending = new Promise(() => {});
        let callback = {};
        let abandoned = {};
        let all = {};
        let any = {};
        let settled = {};
        registry.register(callback, undefined);
        registry.register(abandoned, undefined);
        registry.register(all, undefined);
        registry.register(any, undefined);
        registry.register(settled, undefined);
        pending.finally((x => () => x)(callback));
        new Promise(() => {}).finally((x => () => x)(abandoned));
        Promise.all([Promise.resolve(all), pending]);
        Promise.any([Promise.reject(any), pending]);
        Promise.allSettled([Promise.resolve(settled), pending]);
        callback = abandoned = all = any = settled = undefined;
    "#;
    const DROP: &str = "pending = undefined;";
    let fixture = layout_tests::Fixture::new();
    let mem = MemoryStore::new();
    let sql = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
    let mut a = mem.begin(None).unwrap();
    let mut b = sql.begin(None).unwrap();
    seed(&mut a, CREATE, DROP);
    seed(&mut b, CREATE, DROP);
    let before = [true, false, true, true, true];
    assert_eq!(
        witness_membership(a.finalization_inventory().unwrap()),
        before
    );
    assert_eq!(
        witness_membership(b.finalization_inventory().unwrap()),
        before
    );
    run(&mut a, DROP);
    run(&mut b, DROP);
    assert_eq!(
        witness_membership(a.finalization_inventory().unwrap()),
        [false; 5]
    );
    assert_eq!(
        witness_membership(b.finalization_inventory().unwrap()),
        [false; 5]
    );
    a.discard().unwrap();
    b.discard().unwrap();
}

#[test]
fn suspended_for_await_keeps_the_adapted_sync_iterator_across_reopen() {
    const CREATE: &str = r#"
        const registry = new FinalizationRegistry(() => {});
        const waiting = new Promise(() => {});
        let kept = {};
        let orphan = {};
        registry.register(kept, undefined);
        registry.register(orphan, undefined);
        function make(value) {
            return {
                kept: value,
                [Symbol.iterator]() { return this; },
                next() { return { done: false, value: waiting }; },
                return() { return { done: true }; }
            };
        }
        let iterator = make(kept);
        make(orphan);
        async function walk() { for await (const item of iterator) {} }
        walk();
        iterator = kept = orphan = undefined;
    "#;
    let fixture = layout_tests::Fixture::new();
    let mem = MemoryStore::new();
    {
        let sql = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
        let mut a = mem.begin(None).unwrap();
        let mut b = sql.begin(None).unwrap();
        seed(&mut a, CREATE, "void 0;");
        seed(&mut b, CREATE, "void 0;");
        publish(a, "adapted");
        publish(b, "adapted");
    }
    let sql = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
    let a = mem.begin(Some("adapted")).unwrap();
    let b = sql.begin(Some("adapted")).unwrap();
    assert_eq!(
        witness_membership(a.finalization_inventory().unwrap()),
        [true, false]
    );
    assert_eq!(
        witness_membership(b.finalization_inventory().unwrap()),
        [true, false]
    );
}

#[test]
fn a_pending_return_reaches_the_generator_and_queued_requests_until_drain() {
    const CREATE: &str = r#"
        const registry = new FinalizationRegistry(() => {});
        let settle;
        const pending = new Promise(resolve => { settle = resolve; });
        async function* unused() { yield 1; }
        let generator = unused();
        let queued = {};
        registry.register(generator, undefined);
        registry.register(queued, undefined);
        generator.return(pending);
        generator.next(queued);
        generator = queued = undefined;
    "#;
    const FINISH: &str = "settle(undefined);";
    let fixture = layout_tests::Fixture::new();
    let mem = MemoryStore::new();
    let sql = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
    let mut a = mem.begin(None).unwrap();
    let mut b = sql.begin(None).unwrap();
    seed(&mut a, CREATE, FINISH);
    seed(&mut b, CREATE, FINISH);
    assert_eq!(
        witness_membership(a.finalization_inventory().unwrap()),
        [true, true]
    );
    assert_eq!(
        witness_membership(b.finalization_inventory().unwrap()),
        [true, true]
    );
    run(&mut a, FINISH);
    run(&mut b, FINISH);
    assert_eq!(
        witness_membership(a.finalization_inventory().unwrap()),
        [false, false]
    );
    assert_eq!(
        witness_membership(b.finalization_inventory().unwrap()),
        [false, false]
    );
    a.discard().unwrap();
    b.discard().unwrap();
}

#[test]
fn generator_frames_only_retain_targets_through_live_owners_across_reopen() {
    const CREATE: &str = r#"
        const registry = new FinalizationRegistry(() => {});
        let wake;
        const waiting = new Promise(resolve => { wake = resolve; });
        function* park(x) { yield 1; return x; }
        async function* resumeLater(x) { await waiting; return x; }
        let syncValue = {}, asyncValue = {}, dead = {};
        registry.register(syncValue, undefined);
        registry.register(asyncValue, undefined);
        registry.register(dead, undefined);
        let parked = park(syncValue);
        parked.next();
        let active = resumeLater(asyncValue);
        active.next();
        park(dead).next();
        syncValue = asyncValue = dead = active = undefined;
    "#;
    const FINISH: &str = "parked.next(); wake(undefined);";
    paired_lifetimes(CREATE, FINISH, &[true, true, false], &[false; 3]);
}

#[test]
fn missing_or_stale_generator_frame_prevents_marking() {
    use crate::store::{Change, PointKey, Space, StoreErrorKind};

    fn frame(source: impl FinalizationInventorySource) -> (PointKey, Vec<u8>) {
        let mut after = None;
        loop {
            let InventoryResult::Point { cursor, value } = source
                .next_point(after.as_ref(), read_grant())
                .outcome
                .unwrap()
            else {
                panic!("no suspended generator in fixture")
            };
            if cursor.key().space == Space::Execution
                && cursor.key().key.starts_with(b"script-generator-frame/")
            {
                return (cursor.key().clone(), value);
            }
            after = Some(cursor);
        }
    }

    const CREATE: &str = r#"
        const registry = new FinalizationRegistry(() => {});
        function* park(x) { registry.register(x, undefined); yield 1; return x; }
        const parked = park({});
        parked.next();
    "#;
    const FINISH: &str = "parked.next();";
    let fixture = layout_tests::Fixture::new();
    let mem = MemoryStore::new();
    let sql = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
    let mut a = mem.begin(None).unwrap();
    let mut b = sql.begin(None).unwrap();
    seed(&mut a, CREATE, FINISH);
    seed(&mut b, CREATE, FINISH);
    let saved = frame(a.finalization_inventory().unwrap());
    assert_eq!(frame(b.finalization_inventory().unwrap()), saved);
    publish(a, "valid");
    publish(b, "valid");
    for completed in [false, true] {
        let mut a = mem.begin(Some("valid")).unwrap();
        let mut b = sql.begin(Some("valid")).unwrap();
        let change = if completed {
            run(&mut a, FINISH);
            run(&mut b, FINISH);
            Change::Put(saved.0.clone(), saved.1.clone())
        } else {
            Change::Delete(saved.0.clone())
        };
        a.stage_group(std::slice::from_ref(&change)).unwrap();
        b.stage_group(&[change]).unwrap();
        for err in [
            trace::witnesses(&a.finalization_inventory().unwrap(), directory_grant()).unwrap_err(),
            trace::witnesses(&b.finalization_inventory().unwrap(), directory_grant()).unwrap_err(),
        ] {
            assert_eq!(err.kind, StoreErrorKind::Corrupt);
            assert!(err.diagnostic.contains("generator"), "{err}");
        }
        a.discard().unwrap();
        b.discard().unwrap();
    }
}

#[test]
fn exhausted_cursor_and_replaced_regexp_property_release_their_targets() {
    const CREATE: &str = r#"
        const registry = new FinalizationRegistry(() => {});
        let array = [{}];
        registry.register(array, undefined);
        registry.register(array[0], undefined);
        const iterator = array.values();
        array = undefined;
        const stringIterator = "😀a"[Symbol.iterator]();
        stringIterator.next();
        const pattern = /a/g;
        pattern.lastIndex = {};
        registry.register(pattern.lastIndex, undefined);
    "#;
    const FINISH: &str = "iterator.next(); iterator.next(); pattern.lastIndex = 0;";
    paired_lifetimes(CREATE, FINISH, &[true; 3], &[false; 3]);
}

fn paired_lifetimes(create: &str, edit: &str, before: &[bool], after: &[bool]) {
    let fixture = layout_tests::Fixture::new();
    let mem = MemoryStore::new();
    let sql = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
    let mut a = mem.begin(None).unwrap();
    let mut b = sql.begin(None).unwrap();
    seed(&mut a, create, edit);
    seed(&mut b, create, edit);
    publish(a, "before");
    publish(b, "before");
    drop(sql);
    let sql = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
    let mut a = mem.begin(Some("before")).unwrap();
    let mut b = sql.begin(Some("before")).unwrap();
    assert_eq!(
        witness_membership(a.finalization_inventory().unwrap()),
        before
    );
    assert_eq!(
        witness_membership(b.finalization_inventory().unwrap()),
        before
    );
    run(&mut a, edit);
    run(&mut b, edit);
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
    let a = mem.begin(Some("before")).unwrap();
    let b = sql.begin(Some("before")).unwrap();
    assert_eq!(
        witness_membership(a.finalization_inventory().unwrap()),
        before
    );
    assert_eq!(
        witness_membership(b.finalization_inventory().unwrap()),
        before
    );
    a.discard().unwrap();
    b.discard().unwrap();
}

#[test]
fn hardened_sparse_100_mib_view_reaches_its_buffer_through_a_tiny_alias() {
    const CREATE: &str = r#"
        const registry = new FinalizationRegistry(() => {});
        let full = new Uint8Array(104857600);
        let tiny = new Uint8Array(full.buffer, 4096, 1);
        full[0] = 23;
        full[104857599] = 77;
        harden(full);
        registry.register(full.buffer, undefined);
        registry.register(full, undefined);
        registry.register(tiny, undefined);
        full = undefined;
    "#;
    const DROP: &str = r#"
        if (new Uint8Array(tiny.buffer)[104857599] !== 77) throw 1;
        tiny = undefined;
    "#;
    paired_lifetimes(CREATE, DROP, &[true, false, true], &[false; 3]);
}

#[test]
fn saved_return_value_is_retained_by_pending_finally_until_resume() {
    const CREATE: &str = r#"
        const registry = new FinalizationRegistry(() => {});
        let wake;
        const pending = new Promise(resolve => { wake = resolve; });
        function make() {
            const target = {};
            registry.register(target, undefined);
            return target;
        }
        async function park() {
            try { return make(); } finally { await pending; }
        }
        park();
    "#;
    paired_lifetimes(CREATE, "wake(undefined);", &[true], &[false]);
}

#[test]
fn realm_keeps_tagged_template_arrays_after_guest_references_are_dropped() {
    const CREATE: &str = r#"
        const registry = new FinalizationRegistry(() => {});
        function tag(parts) {
            registry.register(parts, undefined);
            registry.register(parts.raw, undefined);
        }
        function visit() { tag`a${0}b`; }
        visit();
        tag`a${0}b`;
        registry.register(["a", "b"], undefined);
    "#;
    paired_lifetimes(
        CREATE,
        "visit();",
        &[true, true, true, true, false],
        &[true, true, true, true, false, true, true],
    );
}

#[test]
fn only_an_active_revoker_retains_the_proxy_target_and_handler() {
    const CREATE: &str = r#"
        const registry = new FinalizationRegistry(() => {});
        let target = {};
        let handler = { get() { throw 1; }, ownKeys() { throw 2; } };
        let pair = Proxy.revocable(target, handler);
        const revoke = pair.revoke;
        registry.register(target, undefined);
        registry.register(handler, undefined);
        registry.register(pair.proxy, undefined);
        registry.register(revoke, undefined);
        target = handler = pair = undefined;
    "#;
    paired_lifetimes(
        CREATE,
        "revoke(); revoke();",
        &[true; 4],
        &[false, false, false, true],
    );
}

#[test]
fn a_live_private_scope_does_not_keep_every_receiver_or_field_alive() {
    const CREATE: &str = r#"
        const registry = new FinalizationRegistry(() => {});
        class Box {
            #value = {};
            #read() { return this.#value; }
            register() {
                registry.register(this, undefined);
                registry.register(this.#read(), undefined);
            }
        }
        let live = new Box();
        live.register();
        new Box().register();
    "#;
    paired_lifetimes(
        CREATE,
        "live = undefined;",
        &[true, true, false, false],
        &[false; 4],
    );
}

mod authority;
mod captures;
mod collection;
mod derived;
mod enumerations;
mod object_endpoints;
mod parked_classes;
mod symbols;

#[test]
fn unmapped_arguments_retain_values_until_the_arguments_object_is_released() {
    const CREATE: &str = r#"
        const registry = new FinalizationRegistry(() => {});
        function grab(x) {
            registry.register(x, undefined);
            x = undefined;
            return arguments;
        }
        let args = grab({});
    "#;
    paired_lifetimes(CREATE, "args = undefined;", &[true], &[false]);
}

#[test]
fn nested_saved_spreads_release_their_entries_when_the_calls_finish() {
    const CREATE: &str = r#"
        const registry = new FinalizationRegistry(() => {});
        let wake;
        const pending = new Promise(resolve => { wake = resolve; });
        function make() {
            const target = {};
            registry.register(target, undefined);
            return target;
        }
        function consume() {}
        async function park() {
            consume(...[make()], [,, ...[make()], await pending]);
        }
        function* produce() { consume(...[make()], yield 1); }
        async function* later() { consume(...[make()], yield 2); }
        const a = produce();
        const b = later();
        park();
        a.next();
        b.next();
    "#;
    paired_lifetimes(
        CREATE,
        "wake(undefined); a.next(); b.next();",
        &[true; 4],
        &[false; 4],
    );
}

mod later;
