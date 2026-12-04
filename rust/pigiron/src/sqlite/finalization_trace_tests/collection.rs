//! Compare provisional collection edits without applying them to native writers.

use std::collections::BTreeMap;

use super::*;
use crate::{
    heap::{
        finalization_cells::{self as cells, CellFrame, TokenRange, ACTIVE_CELL},
        weak::{MAP_MEMBERSHIP, MAP_VALUE, SET_MEMBERSHIP},
    },
    store::{
        finalization_eligibility::{
            collection_key, inspect_locator,
            records::{decode_owner, decode_vat, ClearedFrame},
            Cell, Order,
        },
        Change, PointKey, Space, StoreError,
    },
};

const CREATE: &str = r#"
    let liveTarget = {};
    let liveToken = {};
    let deadTarget = {};
    let deadToken = {};
    let aliasDead = {};
    const aliasLive = {};
    let held = { marker: {} };
    const registry = new FinalizationRegistry(() => {});
    let changingOwner = new FinalizationRegistry(() => {});
    let droppedOwner = new FinalizationRegistry(() => {});

    registry.register(deadTarget, held, liveToken);
    registry.register(liveTarget, held, deadToken);
    registry.register(aliasDead, held, aliasDead);
    registry.register(aliasLive, held, aliasLive);
    changingOwner.register(liveTarget, held, liveToken);
    changingOwner.register(deadTarget, held, deadToken);
    droppedOwner.register(aliasLive, { dropped: 1 }, aliasLive);

    const map = new WeakMap();
    map.set(deadTarget, {});
    map.set(liveTarget, 7);
    const set = new WeakSet();
    set.add(deadTarget);
    set.add(liveTarget);
    deadTarget = deadToken = aliasDead = droppedOwner = held = undefined;
"#;
const EDIT: &str = "liveTarget = liveToken = changingOwner = undefined;";

type Image = BTreeMap<PointKey, Vec<u8>>;
type Delta = BTreeMap<PointKey, Option<Vec<u8>>>;

fn inventory(source: &impl InventoryReader) -> Image {
    let mut rows = BTreeMap::new();
    let mut after = None;
    loop {
        let step = source.next_point(after.as_ref(), read_grant());
        match step.outcome.unwrap() {
            InventoryResult::Point { cursor, value } => {
                assert!(rows.insert(cursor.key().clone(), value).is_none());
                after = Some(cursor);
            }
            InventoryResult::Exhausted => return rows,
            InventoryResult::Deferred => panic!("collection fixture exceeded inventory allowance"),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Rehearsal {
    Unchanged,
    StripActiveToken,
    Clear { retain_token: bool },
    Retire,
}

fn heap_address(tag: u8, words: &[u64]) -> PointKey {
    let mut key = vec![tag];
    key.extend(words.iter().flat_map(|word| word.to_be_bytes()));
    PointKey {
        space: Space::Heap,
        key,
    }
}

fn cleared_bytes(token: Option<&[u8]>, held_width: usize) -> Vec<u8> {
    let token = token.unwrap_or_default();
    let mut frame = vec![2];
    frame.extend_from_slice(&1_u64.to_be_bytes());
    frame.push(u8::try_from(token.len()).unwrap());
    frame.extend_from_slice(token);
    frame.extend_from_slice(&u32::try_from(held_width).unwrap().to_be_bytes());
    frame
}

fn expected(rows: &Image, edited: bool) -> (Delta, Vec<Cell>) {
    use Rehearsal::*;
    let cases = if edited {
        [
            Clear {
                retain_token: false,
            },
            Clear {
                retain_token: false,
            },
            Clear {
                retain_token: false,
            },
            Unchanged,
            Retire,
            Retire,
            Retire,
        ]
    } else {
        [
            Clear { retain_token: true },
            StripActiveToken,
            Clear {
                retain_token: false,
            },
            Unchanged,
            Unchanged,
            Clear {
                retain_token: false,
            },
            Retire,
        ]
    };
    let active: BTreeMap<_, _> = rows
        .iter()
        .filter_map(|(key, record)| {
            if key.space != Space::Heap || key.key.first() != Some(&ACTIVE_CELL) {
                return None;
            }
            let (owner, cell) = cells::decode_cell_key(&key.key, ACTIVE_CELL).unwrap();
            Some((cell, (owner, key, CellFrame::decode(record).unwrap())))
        })
        .collect();
    assert_eq!(active.len(), cases.len());
    let collection = std::num::NonZeroU64::new(1).unwrap();
    let collection_point = PointKey {
        space: Space::Allocation,
        key: b"finalization-collection".to_vec(),
    };
    assert_eq!(collection_key(), collection_point);
    assert!(!rows.contains_key(&collection_point));
    let mut delta = Delta::from([(
        collection_point,
        Some(collection.get().to_be_bytes().to_vec()),
    )]);
    let mut cleared = Vec::new();

    for ((&ordinal, (owner, key, frame)), rehearsal) in active.iter().zip(cases) {
        let held = cells::held_key(*owner, ordinal);
        assert_eq!(rows[&held].len(), frame.held_width);
        let token_key =
            TokenRange::new(*owner, frame.token.expect("fixture registers with a token"))
                .unwrap()
                .index_key(ordinal);
        assert_eq!(rows[&token_key], [1]);
        match rehearsal {
            Unchanged => (),
            StripActiveToken => {
                delta.insert(
                    (*key).clone(),
                    Some(CellFrame::encode(frame.target, None, frame.held_width).unwrap()),
                );
                delta.insert(token_key, None);
            }
            Clear { retain_token } => {
                let owner =
                    std::num::NonZeroU64::new(u64::from_be_bytes(owner.to_bytes())).unwrap();
                let cell = Cell {
                    owner,
                    order: Order {
                        clearing_input: collection,
                        ordinal,
                    },
                };
                let token = if retain_token { frame.token } else { None };
                delta.insert((*key).clone(), Some(cleared_bytes(token, frame.held_width)));
                delta.insert(
                    heap_address(0x23, &[1, ordinal.get()]),
                    Some(owner.get().to_be_bytes().to_vec()),
                );
                delta.insert(
                    heap_address(0x24, &[owner.get(), 1, ordinal.get()]),
                    Some(vec![1]),
                );
                if !retain_token {
                    delta.insert(token_key, None);
                }
                cleared.push(cell);
            }
            Retire => {
                delta.insert((*key).clone(), None);
                delta.insert(held, None);
                delta.insert(token_key, None);
            }
        }
    }

    let mut registration_frames = active.values().map(|(_, _, frame)| frame);
    let dead = registration_frames.next().unwrap().target;
    let live = registration_frames.next().unwrap().target;
    for frame in registration_frames.take(2) {
        assert_eq!(frame.token, Some(frame.target));
    }
    for prefix in [MAP_MEMBERSHIP, MAP_VALUE, SET_MEMBERSHIP] {
        let selected: Vec<_> = rows
            .keys()
            .filter(|key| key.space == Space::Heap && key.key.first() == Some(&prefix))
            .collect();
        assert_eq!(selected.len(), 2);
        for key in selected {
            let target = &key.key[9..];
            assert!(target == dead || target == live);
            if target == dead || edited {
                delta.insert(key.clone(), None);
            }
        }
    }

    // The first four registrations deliberately share the exact held Value.
    let (&first_cell, (first_owner, _, _)) = active.first_key_value().unwrap();
    let original_held = &rows[&cells::held_key(*first_owner, first_cell)];
    for (&ordinal, (owner, _, _)) in active.iter().take(4) {
        assert_eq!(&rows[&cells::held_key(*owner, ordinal)], original_held);
    }
    (delta, cleared)
}

fn edit_map(edits: &[Change]) -> Delta {
    let mut result = Delta::new();
    for edit in edits {
        let (key, body) = match edit {
            Change::Put(key, body) => (key, Some(body.clone())),
            Change::Delete(key) => (key, None),
        };
        assert!(
            result.insert(key.clone(), body).is_none(),
            "duplicate edit at {key:?}"
        );
    }
    result
}

fn check_local_indexes(projected: &Image, source: &Image, cleared: &[Cell]) {
    for &cell in cleared {
        let locator = inspect_locator(
            cell,
            |key, max| {
                assert_ne!(key.key.first(), Some(&cells::HELD));
                assert!(projected.get(key).is_none_or(|body| body.len() <= max));
                Ok(projected.get(key).cloned())
            },
            |key| Ok(projected.get(key).map(Vec::len)),
        )
        .unwrap();
        assert_eq!(projected[&locator.held], source[&locator.held]);
        assert_eq!(
            decode_vat(&locator.vat_index, &projected[&locator.vat_index]).unwrap(),
            cell
        );
        assert_eq!(
            decode_owner(&locator.owner_index, &projected[&locator.owner_index]).unwrap(),
            cell
        );
        let frame = ClearedFrame::decode(&projected[&locator.frame]).unwrap();
        assert_eq!(frame.held_width, locator.held_width);
        assert_eq!(frame.collection.get(), 1);
        if let Some(token_key) = locator.token {
            let (_, token, ordinal) = cells::decode_token_index_key(&token_key.key).unwrap();
            assert_eq!(frame.token, Some(token));
            assert_eq!(ordinal, cell.order.ordinal);
            assert_eq!(projected[&token_key], source[&token_key]);
        } else {
            assert_eq!(frame.token, None);
        }
    }
}

fn rehearse(source: &impl InventoryReader, edited: bool) -> Result<Vec<Change>, StoreError> {
    let rows = inventory(source);
    let (expected, cleared) = expected(&rows, edited);
    let edits = trace::projected_edits(source, directory_grant())?;
    let actual = edit_map(&edits);
    assert_eq!(actual, expected);
    let mut projected = rows.clone();
    // Model the proposal in a plain point map for local record validation.
    for (key, body) in actual {
        match body {
            Some(body) => {
                projected.insert(key, body);
            }
            None => {
                assert!(projected.remove(&key).is_some());
            }
        }
    }
    check_local_indexes(&projected, &rows, &cleared);
    assert_eq!(inventory(source), rows);
    Ok(edits)
}

#[test]
fn paired_provisional_collection_edits_are_exact_and_leave_the_writer_unchanged() {
    let fixture = layout_tests::Fixture::new();
    let path = fixture.database();
    let memory = MemoryStore::new();
    let sqlite = SqliteStore::open_finalization_cells(&path).unwrap();
    let mut a = memory.begin(None).unwrap();
    let mut b = sqlite.begin(None).unwrap();
    seed(&mut a, CREATE, EDIT);
    seed(&mut b, CREATE, EDIT);
    let original = rehearse(&a.finalization_inventory().unwrap(), false).unwrap();
    assert_eq!(
        rehearse(&b.finalization_inventory().unwrap(), false).unwrap(),
        original
    );
    publish(a, "collection-baseline");
    publish(b, "collection-baseline");
    drop(sqlite);

    let sqlite = SqliteStore::open_finalization_cells(&path).unwrap();
    let mut a = memory.begin(Some("collection-baseline")).unwrap();
    let mut b = sqlite.begin(Some("collection-baseline")).unwrap();
    assert_eq!(
        rehearse(&a.finalization_inventory().unwrap(), false).unwrap(),
        original
    );
    assert_eq!(
        rehearse(&b.finalization_inventory().unwrap(), false).unwrap(),
        original
    );
    run(&mut a, EDIT);
    run(&mut b, EDIT);
    let edited = rehearse(&a.finalization_inventory().unwrap(), true).unwrap();
    assert_ne!(edited, original);
    assert_eq!(
        rehearse(&b.finalization_inventory().unwrap(), true).unwrap(),
        edited
    );
    a.discard().unwrap();
    b.discard().unwrap();

    let a = memory.begin(Some("collection-baseline")).unwrap();
    let b = sqlite.begin(Some("collection-baseline")).unwrap();
    assert_eq!(
        rehearse(&a.finalization_inventory().unwrap(), false).unwrap(),
        original
    );
    assert_eq!(
        rehearse(&b.finalization_inventory().unwrap(), false).unwrap(),
        original
    );
}

#[test]
fn an_empty_collection_proposes_only_its_ordinal() {
    fn assert_empty_rehearsal(source: &impl InventoryReader) {
        let original = inventory(source);
        let key = collection_key();
        assert!(!original.contains_key(&key));
        assert_eq!(
            trace::projected_edits(source, directory_grant()).unwrap(),
            [Change::Put(key, 1_u64.to_be_bytes().to_vec())]
        );
        assert_eq!(inventory(source), original);
    }

    let fixture = layout_tests::Fixture::new();
    let memory = MemoryStore::new();
    let sqlite = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
    let mut a = memory.begin(None).unwrap();
    let mut b = sqlite.begin(None).unwrap();
    seed(&mut a, "let state = {};", "void 0;");
    seed(&mut b, "let state = {};", "void 0;");
    assert_empty_rehearsal(&a.finalization_inventory().unwrap());
    assert_empty_rehearsal(&b.finalization_inventory().unwrap());
}
