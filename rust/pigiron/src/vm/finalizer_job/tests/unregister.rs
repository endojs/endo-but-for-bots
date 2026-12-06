use super::*;
use crate::{
    heap::{finalization_cells as cells, ObjectId},
    store::{
        finalization_eligibility::{records, Cell, Order},
        PointKey,
    },
};

#[cfg(feature = "native-sqlite")]
mod sqlite;

const UNREGISTER: &str = r#"
    globalThis.events = 'start;';
    globalThis.alias = { id: 1, hits: 0 };
    globalThis.sharedToken = {};
    globalThis.reactionToken = {};
    globalThis.activeTarget = {};
    globalThis.a = new FinalizationRegistry(function (held) {
        events += 'A' + held.id + ';';
        held.hits++;
        out(new Uint8Array([held.id]));
        if (held.id === 1) {
            // Ordinal 6 shares a token with pending ordinal 3.
            a.register(activeTarget, { id: 6 }, sharedToken);
            events += a.unregister(sharedToken) ? 'removed;' : 'missing;';
            events += a.unregister(sharedToken) ? 'duplicate;' : 'absent;';
            // Ordinal 7 is active and survives this delivery.
            a.register(activeTarget, { id: 7 });
            Promise.resolve().then(() => {
                events += b.unregister(reactionToken) ? 'pRemoved;' : 'pMissing;';
                held.hits++;
                out(new Uint8Array([7]));
            });
        }
        if (held.id === 3) {
            Promise.resolve().then(() => { events += 'pA3;'; });
            throw 'stop after consuming A3';
        }
    });
    globalThis.b = new FinalizationRegistry(held => { events += 'B' + held.id + ';'; });
    {
        const target = {};
        a.register(target, alias);
        // B's first registration shares the token, but belongs to B.
        b.register(target, { id: 1 }, sharedToken);
        a.register(target, { id: 2 }, sharedToken);
        a.register(target, { id: 3 });
        b.register(target, { id: 2 }, reactionToken);
    }
"#;

fn owner(group: &mut impl StoreGroup, name: &str) -> ObjectId {
    let global = compartment_global(group, COMPARTMENT).unwrap().unwrap();
    let key = name.encode_utf16().collect::<Vec<_>>();
    match Heap::new(group).get_property(global, &key).unwrap() {
        Value::Object(owner) => owner,
        value => panic!("missing {name}: {value:?}"),
    }
}

fn ordinal(value: u64) -> NonZeroU64 {
    NonZeroU64::new(value).unwrap()
}

fn pending_keys(owner: ObjectId, cell: u64) -> [PointKey; 4] {
    let cell = ordinal(cell);
    let locator = Cell {
        owner: owner.nonzero().unwrap(),
        order: Order {
            clearing_input: NonZeroU64::MIN,
            ordinal: cell,
        },
    };
    [
        cells::cell_key(owner, cell),
        cells::held_key(owner, cell),
        records::vat_record(locator).0,
        records::owner_record(locator).0,
    ]
}

fn token_key(group: &mut impl StoreGroup, owner_id: ObjectId, name: &str, cell: u64) -> PointKey {
    let token = owner(group, name);
    let mut heap = Heap::new(group);
    let token = heap.weak_key(&Value::Object(token)).unwrap().unwrap();
    heap.finalization_token_range(owner_id, &token)
        .unwrap()
        .index_key(ordinal(cell))
}

fn mixed_token_keys(group: &mut impl StoreGroup, a: ObjectId, b: ObjectId) -> [PointKey; 4] {
    [
        token_key(group, b, "sharedToken", 2),
        token_key(group, a, "sharedToken", 3),
        token_key(group, b, "reactionToken", 5),
        token_key(group, a, "sharedToken", 6),
    ]
}

fn assert_pending(group: &mut impl StoreGroup, owner: ObjectId, cell: u64, expected: bool) {
    for record in group.read(&pending_keys(owner, cell)).unwrap() {
        assert_eq!(record.is_some(), expected, "registration {cell}");
    }
}

fn assert_mixed_cleanup(group: &mut MemoryGroup<'_>, index: &Index, ran_third: bool) {
    let suffix = if ran_third {
        "A3;pRemoved;pA3;"
    } else {
        "pRemoved;"
    };
    guest_state(group, &format!("start;A1;removed;absent;{suffix}"), 2);
    let bytes: &[u8] = if ran_third { &[1, 3, 7] } else { &[1, 7] };
    let outputs = group.staged_outputs();
    assert_eq!(outputs.len(), bytes.len());
    for (output, byte) in outputs.iter().zip(bytes) {
        assert_eq!(output.tag, 69);
        assert_eq!(output.payload, [*byte]);
    }
    let a = owner(group, "a");
    let b = owner(group, "b");
    assert_pending(group, a, 1, false);
    assert_pending(group, b, 2, true);
    assert_pending(group, a, 3, false);
    assert_pending(group, a, 4, !ran_third);
    assert_pending(group, b, 5, false);
    assert_pending(group, a, 6, false);
    let records = group.read(&pending_keys(a, 7)).unwrap();
    assert!(records[..2].iter().all(Option::is_some));
    assert!(records[2..].iter().all(Option::is_none));
    cells::CellFrame::decode(records[0].as_deref().unwrap()).unwrap();
    let token_keys = mixed_token_keys(group, a, b);
    let tokens = group.read(&token_keys).unwrap();
    assert!(tokens[0].is_some());
    assert!(tokens[1..].iter().all(Option::is_none));
    assert_eq!(index.owner_seeks, if ran_third { 2 } else { 1 });
}

#[test]
fn unregister_updates_cleanup_successor_and_fifo_reactions() {
    let store = MemoryStore::new();
    for limit in [1, 3] {
        let mut group = store.begin(None).unwrap();
        prepare(&mut group, UNREGISTER);
        let mut index = clear(&mut group);
        quiescent(cleanup(&mut group, &mut index, limit, BUDGET));
        assert_mixed_cleanup(&mut group, &index, limit == 3);
        let found = if limit == 3 {
            "A3;pRemoved;pA3;"
        } else {
            "pRemoved;"
        };
        quiescent(cleanup(&mut group, &mut index, 3, BUDGET));
        guest_state(
            &mut group,
            &format!("start;A1;removed;absent;{found}B1;"),
            2,
        );
        group.discard().unwrap();
    }
}

#[test]
fn mixed_unregister_rolls_back_one_credit_short_and_replays_exactly() {
    let store = MemoryStore::new();
    let mut control = store.begin(None).unwrap();
    prepare(&mut control, UNREGISTER);
    let mut index = clear(&mut control);
    let exact = quiescent(cleanup(&mut control, &mut index, 3, BUDGET));
    assert_mixed_cleanup(&mut control, &index, true);
    control.discard().unwrap();

    let mut group = store.begin(None).unwrap();
    prepare(&mut group, UNREGISTER);
    let mut index = clear(&mut group);
    let a = owner(&mut group, "a");
    let b = owner(&mut group, "b");
    let keys = [(a, 1), (b, 2), (a, 3), (a, 4), (b, 5), (a, 6), (a, 7)]
        .into_iter()
        .flat_map(|(owner, cell)| pending_keys(owner, cell))
        .chain(mixed_token_keys(&mut group, a, b))
        .chain([cells::allocation_key()])
        .collect::<Vec<_>>();
    let before = group.read(&keys).unwrap();
    let short = exact - 1;
    let outcome = cleanup(&mut group, &mut index, 3, short);
    assert!(matches!(outcome, DeliveryProgress::FuelExhausted { fuel } if fuel.initial == short));
    assert_eq!(group.read(&keys).unwrap(), before);
    guest_state(&mut group, "start;", 0);
    assert_eq!(index.owner_seeks, 0);
    assert!(group.staged_outputs().is_empty());

    assert_eq!(quiescent(cleanup(&mut group, &mut index, 3, exact)), exact);
    assert_mixed_cleanup(&mut group, &index, true);
    group.discard().unwrap();
}

#[test]
fn ordinary_delivery_refuses_a_cleared_registration() {
    const SOURCE: &str = "a.unregister(sharedToken);";
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    prepare(&mut group, UNREGISTER);
    install(&mut group, SOURCE);
    clear(&mut group);
    let result = run_delivery(&mut group, COMPARTMENT, SOURCE, BUDGET);
    assert!(matches!(result, Err(error) if error.kind == crate::store::StoreErrorKind::Corrupt));
    group.discard().unwrap();
}
