//! Exercise the reserved logical points on a private WAL database. This
//! fixture makes no claims about format admission or the GC proof.
use super::*;
use crate::{
    heap::{finalization_cells as cells, object_key},
    sqlite::layout_tests::Fixture,
    store::{
        finalization_eligibility::{collection_key, inspect_locator, records, LocatorCompanions},
        PointKey, Space,
    },
};

fn nz(value: u64) -> NonZeroU64 {
    NonZeroU64::new(value).unwrap()
}

fn seed(db: &mut Connection, a: Cell, b: Cell) {
    db.execute_batch(
        "PRAGMA journal_mode=WAL;
         CREATE TABLE p(s INTEGER, k BLOB, v BLOB NOT NULL, PRIMARY KEY(s,k))
         STRICT, WITHOUT ROWID;",
    )
    .unwrap();
    let tx = db.transaction().unwrap();
    let put = |(key, body): (PointKey, Vec<u8>)| {
        tx.execute(
            "INSERT INTO p VALUES(?1,?2,?3)",
            params![key.space as u8, key.key, body],
        )
        .unwrap();
    };
    put((
        PointKey {
            space: Space::Allocation,
            key: b"object".to_vec(),
        },
        b.owner.get().to_be_bytes().to_vec(),
    ));
    put((
        collection_key(),
        b.order.clearing_input.get().to_be_bytes().to_vec(),
    ));
    put((
        cells::allocation_key(),
        a.order.ordinal.get().to_be_bytes().to_vec(),
    ));
    for cell in [a, b] {
        let owner = cell.owner.into();
        let ordinal = cell.order.ordinal;
        put((object_key(owner, 1), vec![0x27]));
        put(records::vat_record(cell));
        put(records::owner_record(cell));
        let frame = records::ClearedFrame {
            collection: cell.order.clearing_input,
            token: None,
            held_width: 1,
        };
        put((cells::cell_key(owner, ordinal), frame.encode().unwrap()));
        put((cells::held_key(owner, ordinal), vec![0]));
    }
    tx.commit().unwrap();
}

fn first(db: &Connection, through: Order) -> Option<Cell> {
    let upper = records::vat_record(Cell {
        owner: nz(1),
        order: through,
    })
    .0;
    let row = db
        .query_row(
            "SELECT k,v FROM p WHERE s=1 AND k>=x'23' AND k<=?1 ORDER BY k LIMIT 1",
            [&upper.key],
            |row| Ok((row.get::<_, Vec<u8>>(0)?, row.get::<_, Vec<u8>>(1)?)),
        )
        .optional()
        .unwrap();
    row.map(|(key, value)| {
        records::decode_vat(
            &PointKey {
                space: Space::Heap,
                key,
            },
            &value,
        )
        .unwrap()
    })
}

fn inspect(db: &Connection, cell: Cell) -> Result<LocatorCompanions, StoreError> {
    inspect_locator(
        cell,
        |key, max| {
            assert_ne!(key.key.first(), Some(&0x21));
            db.query_row(
                "SELECT v FROM p WHERE s=?1 AND k=?2 AND length(v)<=?3",
                params![key.space as u8, key.key, max],
                |row| row.get(0),
            )
            .optional()
            .map_err(database_error)
        },
        |key| {
            db.query_row(
                "SELECT length(v) FROM p WHERE s=?1 AND k=?2",
                params![key.space as u8, key.key],
                |row| row.get(0),
            )
            .optional()
            .map_err(database_error)
        },
    )
}

fn remove(db: &Connection, cell: Cell) {
    let parts = inspect(db, cell).unwrap();
    assert!(parts.token.is_none());
    for key in [parts.frame, parts.held, parts.vat_index, parts.owner_index] {
        assert_eq!(
            db.execute(
                "DELETE FROM p WHERE s=?1 AND k=?2",
                params![key.space as u8, key.key]
            )
            .unwrap(),
            1
        );
    }
}

#[test]
fn published_gc_records_survive_reopen_and_an_aborted_removal_batch() {
    let fixture = Fixture::new();
    let open = || Connection::open(fixture.database()).unwrap();
    let a = Cell {
        owner: nz(4),
        order: Order {
            clearing_input: nz(1),
            ordinal: nz(256),
        },
    };
    let b = Cell {
        owner: nz(5),
        order: Order {
            clearing_input: nz(2),
            ordinal: nz(1),
        },
    };
    let through = Order::end_of(nz(2));
    seed(&mut open(), a, b);
    let mut db = open();
    let reader = open();
    assert_eq!(first(&db, through), Some(a));
    let tx = db.transaction().unwrap();
    remove(&tx, a);
    assert_eq!(first(&tx, through), Some(b));
    remove(&tx, b);
    assert_eq!(first(&tx, through), None);
    assert_eq!(first(&reader, through), Some(a));
    tx.rollback().unwrap();
    drop(db);
    let mut db = open();
    assert_eq!(first(&db, through), Some(a));
    let tx = db.transaction().unwrap();
    remove(&tx, a);
    remove(&tx, b);
    tx.commit().unwrap();
    assert_eq!(first(&reader, through), None);
    drop(reader);
    drop(db);
    let db = open();
    assert_eq!(first(&db, through), None);
    let left: usize = db
        .query_row(
            "SELECT count(*) FROM p WHERE s=1 AND k>=x'20' AND k<x'25'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(left, 0);
}
