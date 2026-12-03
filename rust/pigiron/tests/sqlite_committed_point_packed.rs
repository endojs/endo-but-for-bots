#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

use pigiron::sqlite::{
    Head, InventoryBudget, InventoryPointProgress, InventoryPointStep, InventoryWork, PointKey,
    Space, SqliteStore, StoreErrorKind,
};
use rusqlite::{params, Connection};

const LARGE: usize = 1024 * 1024;
const POINT_PREFIX_OPERATIONS: u64 = 3;
const PACK_SEEK: u64 = 35;
const PACK_WIDTH: u64 = 36;

struct Fixture {
    directory: PathBuf,
    store: SqliteStore,
    connection: Connection,
    head: Head,
}

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let directory = std::env::temp_dir().join(format!(
            "pigiron-committed-packed-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&directory).unwrap();
        let path = directory.join("checkpoint.sqlite");
        let store = SqliteStore::open(&path).unwrap();
        let connection = Connection::open(&path).unwrap();
        connection
            .execute_batch("UPDATE pigiron_meta SET version = '16', revision = 'r1'")
            .unwrap();
        let head = store.snapshot().unwrap().unwrap();
        Self {
            directory,
            store,
            connection,
            head,
        }
    }

    fn pack(&self, representative: &PointKey, data: &[u8]) {
        self.connection
            .execute(
                "INSERT OR REPLACE INTO pigiron_set_mask_pack VALUES (1, ?1, ?2)",
                params![representative.key, data],
            )
            .unwrap();
    }

    fn spill(&self, point: &PointKey, data: &[u8]) {
        self.connection
            .execute(
                "INSERT INTO pigiron_collection VALUES (1, ?1, ?2)",
                params![point.key, data],
            )
            .unwrap();
    }

    fn read(&self, point: &PointKey, operations: u64, bytes: u64) -> InventoryPointStep {
        self.store.read_committed_point(
            &self.head,
            point,
            InventoryBudget {
                record_operations: operations,
                logical_bytes: bytes,
            },
        )
    }

    fn prefix(&self, point: &PointKey) -> InventoryWork {
        let step = self.read(point, POINT_PREFIX_OPERATIONS, u64::MAX);
        assert_eq!(step.progress.unwrap(), InventoryPointProgress::Deferred);
        assert_eq!(step.work.record_operations, POINT_PREFIX_OPERATIONS);
        step.work
    }

    fn assert_parity(&self, point: &PointKey, expected: Option<Vec<u8>>) {
        let native = self.store.read(&self.head, std::slice::from_ref(point));
        assert_eq!(native.unwrap(), [expected]);
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.directory).unwrap();
    }
}

fn mask(owner: u64, depth: u8, prefix: u64) -> PointKey {
    let mut key = vec![0x1a];
    key.extend(owner.to_be_bytes());
    key.extend(0_u64.to_be_bytes());
    key.push(depth);
    key.extend(prefix.to_be_bytes());
    PointKey {
        space: Space::Heap,
        key,
    }
}

#[test]
fn packed_point_charges_each_required_seek_and_matches_foreground_precedence() {
    use InventoryPointProgress::{Deferred, Missing, Point};

    let fixture = Fixture::new();
    let zero = mask(1, 0, 0);
    let inline = mask(1, 15, 0);
    let empty = mask(1, 1, 0);
    let large = mask(1, 2, 0);
    let unoccupied = mask(1, 3, 0);
    let missing = mask(2, 15, 0);
    let sibling_rep = mask(1, 2, 0x10);
    let sibling = mask(1, 2, 0x1f);

    let mut pack = [0; 36];
    pack[..2].copy_from_slice(&(1_u16 << 15).to_be_bytes());
    pack[2..4].copy_from_slice(&((1_u16 << 1) | (1_u16 << 2)).to_be_bytes());
    pack[34..].copy_from_slice(&[0xaa, 0xbb]);
    fixture.pack(&zero, &pack);
    fixture.spill(&empty, &[]);
    fixture.spill(&large, &vec![0xdd; LARGE]);
    // The foreground selects the pack slot before considering a raw collection row.
    fixture.spill(&inline, &[0xcc; 3]);
    fixture.spill(&unoccupied, &[0xcc; 3]);
    fixture.spill(&missing, &[0xcc; 3]);

    fixture.pack(&sibling_rep, &{
        let mut pack = [0; 36];
        pack[..2].copy_from_slice(&(1_u16 << 15).to_be_bytes());
        pack[34..].copy_from_slice(&[9, 8]);
        pack
    });

    let prefix = fixture.prefix(&inline);
    let check = |point, operations, grant, expected, used_operations, used_bytes| {
        let step = fixture.read(
            point,
            prefix.record_operations + operations,
            prefix.logical_bytes + grant,
        );
        assert_eq!(step.progress.unwrap(), expected);
        assert_eq!(
            step.work.record_operations,
            prefix.record_operations + used_operations
        );
        assert_eq!(step.work.logical_bytes, prefix.logical_bytes + used_bytes);
        assert_eq!(step.work.fullscan_steps, prefix.fullscan_steps);
        assert_eq!(step.work.sorts, prefix.sorts);
        assert_eq!(step.work.autoindex_rows, prefix.autoindex_rows);
        assert!(
            step.work.vm_steps <= prefix.vm_steps + 100,
            "{:?}",
            step.work
        );
    };

    let pack = PACK_SEEK + PACK_WIDTH;
    let spill = pack + PACK_SEEK;
    check(&missing, 1, PACK_SEEK - 1, Deferred, 0, 0);
    check(&missing, 1, PACK_SEEK, Missing, 1, PACK_SEEK);
    check(&unoccupied, 1, pack - 1, Deferred, 1, PACK_SEEK);
    check(&unoccupied, 1, pack, Missing, 1, pack);
    check(&inline, 1, pack + 1, Deferred, 1, pack);
    check(&inline, 1, pack + 2, Point(vec![0xaa, 0xbb]), 1, pack + 2);
    check(&sibling, 1, pack + 2, Point(vec![9, 8]), 1, pack + 2);
    check(&empty, 1, spill, Deferred, 1, pack);
    check(&empty, 2, spill - 1, Deferred, 1, pack);
    check(&empty, 2, spill, Point(vec![]), 2, spill);
    check(&large, 2, spill + LARGE as u64 - 1, Deferred, 2, spill);
    check(
        &large,
        2,
        spill + LARGE as u64,
        Point(vec![0xdd; LARGE]),
        2,
        spill + LARGE as u64,
    );
    fixture.assert_parity(&missing, None);
    fixture.assert_parity(&unoccupied, None);
    fixture.assert_parity(&inline, Some(vec![0xaa, 0xbb]));
    fixture.assert_parity(&sibling, Some(vec![9, 8]));
    fixture.assert_parity(&empty, Some(vec![]));
    fixture.assert_parity(&large, Some(vec![0xdd; LARGE]));

    fixture
        .connection
        .execute_batch("UPDATE pigiron_meta SET revision = 'r2'")
        .unwrap();
    let stale = fixture.read(&inline, u64::MAX, u64::MAX);
    assert_eq!(stale.progress.unwrap_err().kind, StoreErrorKind::Stale);
    assert_eq!(stale.work.record_operations, 2);
    let native = fixture.store.read(&fixture.head, &[inline]);
    assert_eq!(native.unwrap_err().kind, StoreErrorKind::Stale);
}

#[test]
fn malformed_packed_points_are_rejected_at_the_first_decidable_boundary() {
    use InventoryPointProgress::Deferred;

    let fixture = Fixture::new();
    let representative = mask(1, 0, 0);
    let escape = mask(1, 1, 0);
    let prefix = fixture.prefix(&escape);
    let read = |bytes| {
        fixture.read(
            &escape,
            POINT_PREFIX_OPERATIONS + 2,
            prefix.logical_bytes + bytes,
        )
    };
    let assert_corrupt = |bytes, used| {
        let step = read(bytes);
        assert_eq!(step.progress.unwrap_err().kind, StoreErrorKind::Corrupt);
        assert_eq!(step.work.logical_bytes, prefix.logical_bytes + used);
        assert_eq!(
            fixture
                .store
                .read(&fixture.head, std::slice::from_ref(&escape))
                .unwrap_err()
                .kind,
            StoreErrorKind::Corrupt,
        );
    };

    let pack = PACK_SEEK + PACK_WIDTH;
    let spill = pack + PACK_SEEK;
    // Observe a wrong width without materializing the oversized packed value.
    fixture
        .connection
        .execute_batch("PRAGMA ignore_check_constraints = ON")
        .unwrap();
    fixture.pack(&representative, &vec![0; LARGE]);
    assert_corrupt(PACK_SEEK, PACK_SEEK);

    let mut data = [0; 36];
    data[1] = 2;
    data[3] = 2;
    fixture.pack(&representative, &data);
    assert_eq!(read(pack - 1).progress.unwrap(), Deferred);
    assert_corrupt(pack, pack);

    data[1] = 0;
    fixture.pack(&representative, &data);
    assert_eq!(read(spill - 1).progress.unwrap(), Deferred);
    assert_corrupt(spill, spill);
    fixture.spill(&escape, &[1, 2]);
    assert_corrupt(spill, spill);
}
