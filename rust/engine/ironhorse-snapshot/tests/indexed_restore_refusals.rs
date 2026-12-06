//! Malformed record and Map header cases at the indexed restore boundary.

use ironhorse_snapshot::machine::{
    begin_store_session, catch_store_fault, checkpoint_to_store, resume_from_store_lazy,
    MachineSnapshot, StoreSession,
};
use ironhorse_snapshot::store::{
    encoded_slot_targets, image_to_batch_unchecked, CommitVerifier, HeapStore, HeapStoreCommit,
    MemoryStore, StoreError, StoreManifest,
};
use ironhorse_snapshot::{encode_slot, CommitToken, Signature, SnapshotError, SLOT_RECORD_BYTES};
use ironhorse_vm::trial_map::TrialMapHeader;
use ironhorse_vm::{ChunkOffset, Interp, Kind, Payload, Slot, SlotIndex, SLOTS_PER_PAGE};
use std::{cell::RefCell, rc::Rc, sync::Arc};

#[path = "common/compile.rs"]
mod guest_compile;

/// A read-only indexed backend whose point records and headers can disagree
/// with an otherwise intact committed checkpoint.
struct IndexedFixture {
    backing: MemoryStore,
    headers: Vec<TrialMapHeader>,
    record_override: Option<(u32, Vec<u8>)>,
}

impl HeapStore for IndexedFixture {
    fn supports_slot_records(&self) -> bool {
        true
    }

    fn acquire_record_lease(&self) -> Result<Arc<()>, StoreError> {
        Ok(Arc::new(()))
    }

    fn read_slot_record(&self, index: u32) -> Result<Vec<u8>, StoreError> {
        if let Some((changed, bytes)) = &self.record_override {
            if *changed == index {
                return Ok(bytes.clone());
            }
        }
        let page = self.backing.read_slot_page(index / SLOTS_PER_PAGE)?;
        let offset = (index % SLOTS_PER_PAGE) as usize * SLOT_RECORD_BYTES;
        Ok(page[offset..offset + SLOT_RECORD_BYTES].to_vec())
    }

    fn trial_map_headers(&self) -> Result<Vec<TrialMapHeader>, StoreError> {
        Ok(self.headers.clone())
    }

    fn manifest(&self) -> Result<StoreManifest, StoreError> {
        self.backing.manifest()
    }

    fn read_small_state(&self) -> Result<Vec<u8>, StoreError> {
        self.backing.read_small_state()
    }

    fn read_slot_page(&self, page: u32) -> Result<Vec<u8>, StoreError> {
        self.backing.read_slot_page(page)
    }

    fn read_chunk_extent(&self, extent: u32) -> Result<Vec<u8>, StoreError> {
        self.backing.read_chunk_extent(extent)
    }

    fn inventory(&self) -> Result<(Vec<usize>, Vec<usize>), StoreError> {
        self.backing.inventory()
    }

    fn read_free_seg(&self, segment: u32) -> Result<Vec<u8>, StoreError> {
        self.backing.read_free_seg(segment)
    }

    fn page_edges(&self) -> Result<Vec<Vec<u32>>, StoreError> {
        self.backing.page_edges()
    }

    fn commit_verified(&mut self, _: &mut CommitVerifier<'_>) -> Result<(), StoreError> {
        panic!("the indexed fixture is read-only")
    }
}

fn signature() -> Signature {
    Signature::new("ironhorse-indexed-restore-refusals")
}

fn encode(slot: Slot) -> Vec<u8> {
    let mut bytes = Vec::new();
    encode_slot(&slot, &mut bytes);
    bytes
}

fn seed_fixture(index_map: bool) -> (IndexedFixture, TrialMapHeader, u32, u32) {
    let (code, names) = guest_compile::compile("globalThis.savedMap = new Map();");
    let mut machine = Interp::new();
    machine.link_intrinsics(&names);
    assert!(machine.run(&code).completed);
    let mut image = machine.snapshot_image_for_testing(&signature()).unwrap();
    let collection = image.collections.first().unwrap();
    let header = TrialMapHeader {
        owner: collection.owner,
        count: collection.entries.len() as u32,
        table_length: collection.table_length,
    };
    if index_map {
        image.collections.remove(0);
    }
    // Unrooted fixture records are first touched explicitly after attachment.
    let record = image.slots.len() as u32;
    let free = record + 1;
    image.slots.extend([Slot::integer(42), Slot::undefined()]);
    image.slot_free.push(free);
    image.slot_live += 1;
    let batch = image_to_batch_unchecked(&image, 1, CommitToken::ZERO);
    let mut backing = MemoryStore::new();
    backing.commit(&batch).unwrap();
    (
        IndexedFixture {
            backing,
            headers: if index_map { vec![header] } else { vec![] },
            record_override: None,
        },
        header,
        record,
        free,
    )
}

fn attach(store: IndexedFixture) -> Result<StoreSession, StoreError> {
    resume_from_store_lazy(Rc::new(RefCell::new(store)), &signature())
}

#[test]
fn indexed_headers_must_be_valid_and_absent_from_coll() {
    let (fixture, _, _, _) = seed_fixture(true);
    assert!(attach(fixture).is_ok());

    let (mut fixture, header, _, _) = seed_fixture(false);
    fixture.headers.push(header);
    assert!(matches!(
        attach(fixture),
        Err(StoreError::Snapshot(SnapshotError::Corrupt(
            "trial map also present in COLL"
        )))
    ));

    let (mut fixture, _, _, _) = seed_fixture(true);
    fixture.headers[0].table_length = 3;
    assert!(matches!(
        attach(fixture),
        Err(StoreError::Snapshot(SnapshotError::Corrupt(
            "invalid indexed Map header"
        )))
    ));
}

#[test]
fn indexed_slot_faults_refuse_malformed_bytes_and_out_of_bounds_edges() {
    let probe = |override_bytes: &dyn Fn(u32, u32) -> Vec<u8>| {
        let (mut fixture, _, index, free) = seed_fixture(false);
        fixture.record_override = Some((index, override_bytes(index, free)));
        let session = attach(fixture).expect("unrooted record is cold on attach");
        catch_store_fault(|| Ok(session.machine().slots().get(SlotIndex(index))))
    };
    assert_eq!(
        probe(&|_, _| encode(Slot::integer(42))),
        Ok(Slot::integer(42))
    );
    assert_eq!(
        probe(&|_, _| vec![u8::MAX; SLOT_RECORD_BYTES]),
        Err(StoreError::Snapshot(SnapshotError::Corrupt(
            "invalid indexed slot"
        )))
    );
    assert_eq!(
        probe(&|_, free| encode(Slot::of(
            Kind::Reference,
            Payload::Reference(SlotIndex(free + 1))
        ))),
        Err(StoreError::Snapshot(SnapshotError::Corrupt(
            "holds an out-of-arena reference"
        )))
    );
    assert_eq!(
        probe(&|_, free| encode(Slot::of(
            Kind::Reference,
            Payload::Reference(SlotIndex(free))
        ))),
        Err(StoreError::Snapshot(SnapshotError::Corrupt(
            "references a free slot"
        )))
    );
    assert_eq!(
        probe(&|_, _| encode(Slot::of(
            Kind::String,
            Payload::String(ChunkOffset(u32::MAX - 1))
        ))),
        Err(StoreError::Snapshot(SnapshotError::Corrupt(
            "holds an out-of-arena chunk offset"
        )))
    );
}

#[test]
fn indexed_slot_projection_refuses_malformed_records() {
    assert_eq!(
        encoded_slot_targets(0, &encode(Slot::integer(42))),
        Ok(vec![])
    );
    assert_eq!(
        encoded_slot_targets(0, &[0; SLOT_RECORD_BYTES - 1]),
        Err(StoreError::Snapshot(SnapshotError::Corrupt(
            "store slot page record length"
        )))
    );
    assert_eq!(
        encoded_slot_targets(0, &[u8::MAX; SLOT_RECORD_BYTES]),
        Err(StoreError::Snapshot(SnapshotError::Corrupt(
            "store slot page record"
        )))
    );
}

#[test]
fn checkpoint_refuses_a_machine_with_a_different_backing_authority() {
    let mut store = MemoryStore::new();
    begin_store_session(Interp::new(), &signature(), &mut store)
        .map_err(|(_, error)| error)
        .unwrap();
    let prior = store.manifest().unwrap();
    let store = Rc::new(RefCell::new(store));
    let mut session = resume_from_store_lazy(store.clone(), &signature()).unwrap();
    *session.machine_mut() = Interp::new();
    assert_eq!(
        checkpoint_to_store(&mut session, &signature(), &mut *store.borrow_mut()),
        Err(StoreError::Snapshot(SnapshotError::Corrupt(
            "commit authority does not match the machine's backing"
        )))
    );
    assert_eq!(store.borrow().manifest().unwrap(), prior);
}
