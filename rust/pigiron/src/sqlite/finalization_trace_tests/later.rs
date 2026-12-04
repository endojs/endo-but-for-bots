//! Later-collection checks over private mixed candidates, never over a writer.
use std::{
    collections::BTreeMap,
    num::NonZeroU64,
    ops::Bound::{Excluded, Unbounded},
    rc::Rc,
};

use super::*;
use crate::{
    heap::finalization_cells::{self as cells, CellFrame, TokenRange, ACTIVE_CELL},
    store::{
        finalization_eligibility::{
            collection_key,
            history::History,
            records::{owner_record, vat_record, ClearedFrame},
            Cell, Order,
        },
        finalization_inventory::{InventoryDirectory, InventoryProgress, InventoryStep, Work},
        Change, PointKey, Space, StoreError, StoreErrorKind,
    },
};

const CREATE: &str = r#"
    const keeper = new FinalizationRegistry(() => {});
    let other = new FinalizationRegistry(() => {});
    let token = {};
    let onlyHeld = {};
    let newLoss = {};
    keeper.register({}, { bridge: onlyHeld }, token);
    other.register({}, { other: 1 });
    keeper.register(onlyHeld, { active: 1 });
    keeper.register(newLoss, { newlyCleared: 1 });
    keeper.register({}, { pending: 1 });
    onlyHeld = undefined;
"#;

const DROP_ROOT: &str = "token = other = newLoss = undefined;";

type Rows = BTreeMap<PointKey, Vec<u8>>;
type Delta = BTreeMap<PointKey, Option<Vec<u8>>>;

fn rows(source: &impl InventoryReader) -> Rows {
    let mut rows = Rows::new();
    let mut after = None;
    loop {
        let step = source.next_point(after.as_ref(), read_grant());
        match step.outcome.unwrap() {
            InventoryResult::Point { cursor, value } => {
                assert!(rows.insert(cursor.key().clone(), value).is_none());
                after = Some(cursor);
            }
            InventoryResult::Exhausted => return rows,
            InventoryResult::Deferred => panic!("guest source exceeds fixture allowance"),
        }
    }
}

struct Candidate {
    identity: Rc<()>,
    rows: Rows,
    sqlite_scratch: bool,
}

impl Candidate {
    fn new(rows: Rows, sqlite_scratch: bool) -> Self {
        Self {
            identity: Rc::new(()),
            rows,
            sqlite_scratch,
        }
    }
}

impl InventoryReader for Candidate {
    fn identity(&self) -> &Rc<()> {
        &self.identity
    }

    fn check_current(&self) -> Result<(), StoreError> {
        Ok(())
    }

    fn open_directory(&self) -> Result<InventoryDirectory<'_>, StoreError> {
        if self.sqlite_scratch {
            InventoryDirectory::sqlite(self)
        } else {
            Ok(InventoryDirectory::memory(self))
        }
    }

    fn read_after(&self, after: Option<&PointKey>, budget: Budget) -> InventoryStep {
        let next = self
            .rows
            .range((after.map_or(Unbounded, Excluded), Unbounded))
            .next();
        let logical_bytes = 1 + next.map_or(0, |(key, value)| (key.key.len() + value.len()) as u64);
        let work = Work {
            record_operations: 1,
            logical_bytes,
        };
        if work.record_operations > budget.record_operations
            || work.logical_bytes > budget.logical_bytes
        {
            return InventoryStep {
                outcome: Ok(InventoryProgress::Deferred),
                work: Work::default(),
            };
        }
        let progress = next.map_or(InventoryProgress::Exhausted, |(key, value)| {
            InventoryProgress::Point {
                key: key.clone(),
                value: value.clone(),
            }
        });
        InventoryStep {
            outcome: Ok(progress),
            work,
        }
    }
}

fn delta(edits: Vec<Change>) -> Delta {
    let mut result = Delta::new();
    for (key, body) in edits.into_iter().map(|change| match change {
        Change::Put(key, value) => (key, Some(value)),
        Change::Delete(key) => (key, None),
    }) {
        assert!(result.insert(key, body).is_none());
    }
    result
}

fn apply(rows: &mut Rows, edits: &Delta) {
    for (key, value) in edits {
        if let Some(value) = value {
            rows.insert(key.clone(), value.clone());
        } else {
            assert!(
                rows.remove(key).is_some(),
                "edit removed an absent row: {key:?}"
            );
        }
    }
}

fn address(tag: u8, words: &[u64]) -> PointKey {
    PointKey {
        space: Space::Heap,
        key: std::iter::once(tag)
            .chain(words.iter().flat_map(|word| word.to_be_bytes()))
            .collect(),
    }
}

fn frame_bytes(collection: u64, width: usize) -> Vec<u8> {
    [
        &[2][..],
        &collection.to_be_bytes(),
        &[0],
        &(width as u32).to_be_bytes(),
    ]
    .concat()
}

fn expected_second(ordinary: &Rows, mixed: &Rows) -> Delta {
    let cells: BTreeMap<_, _> = ordinary
        .iter()
        .filter_map(|(key, body)| {
            if key.space != Space::Heap || key.key.first() != Some(&ACTIVE_CELL) {
                return None;
            }
            let (owner, id) = cells::decode_cell_key(&key.key, ACTIVE_CELL).unwrap();
            Some((id.get(), (owner, CellFrame::decode(body).unwrap())))
        })
        .collect();
    assert_eq!(cells.len(), 5);
    let (keeper, first) = &cells[&1];
    let (other, _) = cells[&2];
    let (same_keeper, next) = &cells[&4];
    assert_eq!(keeper, same_keeper);
    assert_ne!(*keeper, other);
    let keeper_number = u64::from_be_bytes(keeper.to_bytes());
    let other_number = u64::from_be_bytes(other.to_bytes());

    let token = first.token.unwrap();
    let token_row = TokenRange::new(*keeper, token)
        .unwrap()
        .index_key(NonZeroU64::MIN);
    let prior_first = ClearedFrame::decode(&mixed[&address(0x20, &[keeper_number, 1])]).unwrap();
    assert_eq!(prior_first.token, Some(token));
    assert_eq!(prior_first.collection, NonZeroU64::MIN);
    assert_eq!(mixed[&address(0x23, &[1, 2])], other.to_bytes());
    assert_eq!(
        mixed[&address(0x21, &[keeper_number, 1])],
        ordinary[&address(0x21, &[keeper_number, 1])]
    );
    // The second pass must preserve both the active held-only target and the
    // still-eligible no-token cell of the live owner. No rows for either are edited.
    assert_eq!(mixed[&address(0x20, &[keeper_number, 3])][0], 1);
    assert_eq!(mixed[&address(0x20, &[keeper_number, 5])][0], 2);

    Delta::from([
        (collection_key(), Some(2u64.to_be_bytes().to_vec())),
        (
            address(0x20, &[keeper_number, 1]),
            Some(frame_bytes(1, first.held_width)),
        ),
        (token_row, None),
        (address(0x20, &[other_number, 2]), None),
        (address(0x21, &[other_number, 2]), None),
        (address(0x23, &[1, 2]), None),
        (address(0x24, &[other_number, 1, 2]), None),
        (
            address(0x20, &[keeper_number, 4]),
            Some(frame_bytes(2, next.held_width)),
        ),
        (address(0x23, &[2, 4]), Some(keeper.to_bytes().to_vec())),
        (address(0x24, &[keeper_number, 2, 4]), Some(vec![1])),
    ])
}

fn reject(rows: Rows, sqlite_scratch: bool, history: &History) -> StoreError {
    let error = trace::subsequent_edits(
        &Candidate::new(rows, sqlite_scratch),
        directory_grant(),
        history,
    )
    .unwrap_err();
    assert_eq!(error.kind, StoreErrorKind::Corrupt);
    error
}

fn exercise(source: &impl InventoryReader, first: &[Change], sqlite_scratch: bool) -> Delta {
    let mut history = History::default();
    history.apply_collection(first.to_vec()).unwrap();
    let ordinary = rows(source);
    let mut mixed = ordinary.clone();
    apply(&mut mixed, &delta(first.to_vec()));
    let expected = expected_second(&ordinary, &mixed);
    let candidate = Candidate::new(mixed, sqlite_scratch);

    assert!(
        trace::projected_edits(&candidate, directory_grant()).is_err(),
        "format 68 accepted a private successor frame"
    );
    let second = trace::subsequent_edits(&candidate, directory_grant(), &history).unwrap();
    assert_eq!(delta(second.clone()), expected);

    let mut missing = candidate.rows.clone();
    assert!(missing.remove(&address(0x23, &[1, 2])).is_some());
    reject(missing, sqlite_scratch, &history);

    let mut crossed = candidate.rows.clone();
    let keeper = crossed[&address(0x23, &[1, 1])].clone();
    assert_ne!(
        crossed.insert(address(0x23, &[1, 2]), keeper.clone()),
        Some(keeper)
    );
    reject(crossed, sqlite_scratch, &history);

    let mut omitted = candidate.rows;
    let owner = u64::from_be_bytes(
        omitted[&address(0x23, &[1, 2])]
            .as_slice()
            .try_into()
            .unwrap(),
    );
    for point in [
        address(0x20, &[owner, 2]),
        address(0x21, &[owner, 2]),
        address(0x23, &[1, 2]),
        address(0x24, &[owner, 1, 2]),
    ] {
        assert!(omitted.remove(&point).is_some());
    }
    reject(omitted, sqlite_scratch, &history);

    let mut later = ordinary;
    apply(&mut later, &delta(first.to_vec()));
    apply(&mut later, &expected);
    history.apply_collection(second).unwrap();
    let no_change = trace::subsequent_edits(
        &Candidate::new(later.clone(), sqlite_scratch),
        directory_grant(),
        &history,
    )
    .unwrap();
    assert_eq!(
        no_change,
        [Change::Put(collection_key(), 3u64.to_be_bytes().to_vec())]
    );
    let owner = NonZeroU64::new(u64::from_be_bytes(
        later[&address(0x23, &[1, 1])]
            .as_slice()
            .try_into()
            .unwrap(),
    ))
    .unwrap();
    let prior = Cell {
        owner,
        order: Order {
            ordinal: NonZeroU64::MIN,
            clearing_input: NonZeroU64::MIN,
        },
    };
    let replaced = Cell {
        order: Order {
            clearing_input: NonZeroU64::new(2).unwrap(),
            ..prior.order
        },
        ..prior
    };
    let frame = address(0x20, &[owner.get(), 1]);
    let old = ClearedFrame::decode(&later[&frame]).unwrap();
    let relocated = ClearedFrame {
        collection: replaced.order.clearing_input,
        ..old
    }
    .encode()
    .unwrap();
    later.insert(frame, relocated);
    for point in [vat_record(prior).0, owner_record(prior).0] {
        assert!(later.remove(&point).is_some());
    }
    for (key, value) in [vat_record(replaced), owner_record(replaced)] {
        assert!(later.insert(key, value).is_none());
    }
    reject(later, sqlite_scratch, &history);
    expected
}

#[test]
fn later_collection_rechecks_both_active_and_pending_roles_against_prior_history() {
    let fixture = layout_tests::Fixture::new();
    let sql = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
    let mem = MemoryStore::new();
    let mut a = mem.begin(None).unwrap();
    let mut b = sql.begin(None).unwrap();
    seed(&mut a, CREATE, DROP_ROOT);
    seed(&mut b, CREATE, DROP_ROOT);

    let a_first =
        trace::projected_edits(&a.finalization_inventory().unwrap(), directory_grant()).unwrap();
    let b_first =
        trace::projected_edits(&b.finalization_inventory().unwrap(), directory_grant()).unwrap();
    assert_eq!(a_first, b_first);

    run(&mut a, DROP_ROOT);
    run(&mut b, DROP_ROOT);
    assert_eq!(
        exercise(&a.finalization_inventory().unwrap(), &a_first, false),
        exercise(&b.finalization_inventory().unwrap(), &b_first, true)
    );
    a.discard().unwrap();
    b.discard().unwrap();
}
