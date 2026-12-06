//! Ordinary recovery through the public delivery entry points.
#![cfg(feature = "native-delivery")]
#![forbid(unsafe_code)]

use endo::ironhorse_delivery::{DeliveryMachine, Error, Limits, Program};
use ironhorse_snapshot::publication::{
    PublicationCommit, PublicationMetadata, PublicationProfile, PublicationSnapshot,
};
use ironhorse_snapshot::store::{
    CommitVerifier, HeapStore, MemoryStore, StoreError, StoreManifest,
};
use ironhorse_snapshot::SnapshotError;
use ironhorse_store_sqlite::SqliteHeapStore;
use ironhorse_vm::DeliveryControl;
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{atomic::AtomicBool, Arc};

const FUEL: u64 = 1_000_000_000;
// The archived baseline witness uses 2 in the isolated baseline build.
const ADOPT_FRAME_READS: usize = 1;

fn program() -> Program {
    Program::compile(
        &[
            (
                "seed:0",
                include_str!(
                    "../../engine/targets/native/fixtures/native-recovery-reserve/seed-0.js"
                ),
            ),
            (
                "seed:32",
                include_str!(
                    "../../engine/targets/native/fixtures/native-recovery-reserve/seed-32.js"
                ),
            ),
            (
                "seed:512",
                include_str!(
                    "../../engine/targets/native/fixtures/native-recovery-reserve/seed-512.js"
                ),
            ),
            (
                "a",
                include_str!("../../engine/targets/native/fixtures/native-recovery-reserve/a.js"),
            ),
            (
                "b",
                include_str!("../../engine/targets/native/fixtures/native-recovery-reserve/b.js"),
            ),
            (
                "probe",
                include_str!(
                    "../../engine/targets/native/fixtures/native-recovery-reserve/probe.js"
                ),
            ),
        ],
        7,
    )
    .unwrap()
}

#[derive(Clone, Copy, Debug)]
enum ManifestFault {
    Read,
    Token,
}

#[derive(Default)]
struct Reads {
    frames: RefCell<Vec<usize>>,
    controls: Cell<usize>,
    fault: Cell<Option<ManifestFault>>,
    truncate_frame: Cell<bool>,
    displace_head: Cell<bool>,
    body_reads: Cell<usize>,
    pre_reset_body_reads: Cell<Option<usize>>,
}

struct Observed<S> {
    store: S,
    reads: Rc<Reads>,
}

impl<S: HeapStore> HeapStore for Observed<S> {
    fn is_publication_store(&self) -> Result<bool, StoreError> {
        self.store.is_publication_store()
    }

    fn manifest(&self) -> Result<StoreManifest, StoreError> {
        let mut manifest = self.store.manifest()?;
        // The restore's final control check follows the body reads but
        // precedes the manifest used by reserve calculation.
        if self.reads.controls.get() == 2 {
            match self.reads.fault.take() {
                Some(ManifestFault::Read) => return Err(StoreError::Io("final manifest".into())),
                Some(ManifestFault::Token) => manifest.token.0[0] ^= 1,
                None => {}
            }
        }
        Ok(manifest)
    }

    fn read_small_state(&self) -> Result<Vec<u8>, StoreError> {
        self.reads.body_reads.set(self.reads.body_reads.get() + 1);
        let mut frame = self.store.read_small_state()?;
        if self.reads.truncate_frame.replace(false) {
            frame.clear();
        }
        self.reads.frames.borrow_mut().push(frame.len());
        Ok(frame)
    }

    fn read_slot_page(&self, page: u32) -> Result<Vec<u8>, StoreError> {
        self.reads.body_reads.set(self.reads.body_reads.get() + 1);
        self.store.read_slot_page(page)
    }

    fn read_chunk_extent(&self, extent: u32) -> Result<Vec<u8>, StoreError> {
        self.reads.body_reads.set(self.reads.body_reads.get() + 1);
        self.store.read_chunk_extent(extent)
    }

    fn read_free_seg(&self, segment: u32) -> Result<Vec<u8>, StoreError> {
        self.reads.body_reads.set(self.reads.body_reads.get() + 1);
        self.store.read_free_seg(segment)
    }

    fn inventory(&self) -> Result<(Vec<usize>, Vec<usize>), StoreError> {
        self.store.inventory()
    }

    fn page_edges(&self) -> Result<Vec<Vec<u32>>, StoreError> {
        self.store.page_edges()
    }

    fn small_section_hashes(
        &self,
    ) -> Result<[[u8; 32]; ironhorse_snapshot::store_sections::SMALL_SECTION_COUNT], StoreError>
    {
        self.store.small_section_hashes()
    }

    fn commit_verified(&mut self, verify: &mut CommitVerifier<'_>) -> Result<(), StoreError> {
        self.store.commit_verified(verify)
    }

    fn commit_publication_verified(
        &mut self,
        publication: &PublicationCommit<'_>,
        verify: &mut CommitVerifier<'_>,
    ) -> Result<(), StoreError> {
        self.store.commit_publication_verified(publication, verify)
    }

    fn read_publication_metadata(
        &self,
        profile: PublicationProfile,
    ) -> Result<PublicationMetadata, StoreError> {
        let mut metadata = self.store.read_publication_metadata(profile)?;
        let controls = self.reads.controls.get();
        self.reads.controls.set(controls + 1);
        if self.reads.displace_head.replace(false) {
            metadata.head.revision += 1;
            self.reads.pre_reset_body_reads.set(Some(0));
        } else if self.reads.pre_reset_body_reads.get().is_some() && controls == 1 {
            self.reads
                .pre_reset_body_reads
                .set(Some(self.reads.body_reads.get()));
        }
        Ok(metadata)
    }

    fn read_publication(
        &self,
        profile: PublicationProfile,
    ) -> Result<PublicationSnapshot, StoreError> {
        self.store.read_publication(profile)
    }
}

fn seed<S: HeapStore>(store: S, limits: Limits, closures: usize) -> S {
    let mut machine = DeliveryMachine::create(store, program(), limits, b"").unwrap();
    machine
        .deliver(1, &format!("seed:{closures}"), FUEL)
        .unwrap();
    machine.publish([1; 16], b"seed").unwrap();
    machine.into_store()
}

fn verify_frames(reads: &Reads, count: usize, frame_len: usize) -> usize {
    let frames = reads.frames.take();
    assert_eq!(frames, vec![frame_len; count]);
    frames.len()
}

fn reserve_for(manifest: &StoreManifest, frame_len: usize, transaction_len: usize) -> u128 {
    let slot_width = u128::from(manifest.version.slot_width);
    let encoded_bytes = u128::from(manifest.chunk_len)
        + u128::from(manifest.slot_count) * slot_width
        + u128::from(manifest.free_len) * 4
        + frame_len as u128;
    let arena = 1_000_000 * slot_width + 256 * 1024 * 1024;
    2 * (1 + encoded_bytes + 512 + transaction_len as u128) + arena
}

fn observe<S: HeapStore>(
    backend: &str,
    closures: usize,
    store: impl Fn(Limits) -> S,
    reopen: impl Fn(S, Limits) -> S,
) -> (usize, u128, u128) {
    let resume = |limits| {
        let store = reopen(seed(store(limits), limits, closures), limits);
        let manifest = store.manifest().unwrap();
        let frame_len = store.read_small_state().unwrap().len();
        let reads = Rc::new(Reads::default());
        let observed = Observed {
            store,
            reads: reads.clone(),
        };
        let machine = DeliveryMachine::resume(observed, program(), limits).unwrap();
        let resume_frames = verify_frames(&reads, ADOPT_FRAME_READS, frame_len);
        let snapshot = machine.committed().unwrap();
        assert_eq!(snapshot.metadata.frontier, 1);
        assert_eq!(snapshot.metadata.transaction, b"seed");
        assert!(snapshot.pending.is_empty());

        let reserve = reserve_for(&manifest, frame_len, snapshot.metadata.transaction.len());
        assert_eq!(machine.usage().recovery_reserve, reserve);
        (machine, reads, frame_len, reserve, resume_frames)
    };

    let (mut machine, reads, frame_len, reserve, resume_frames) = resume(Limits::default());
    let receipt = machine.deliver(2, "a", FUEL).unwrap();
    let exact = machine.usage().recovery_reserve;
    assert_eq!(exact - reserve, 559_787_557);
    assert_eq!(
        (receipt.raw, receipt.whole, receipt.remaining),
        (2_658_448, 40, FUEL - 40)
    );
    machine.abort().unwrap();
    let abort_frames = verify_frames(&reads, ADOPT_FRAME_READS, frame_len);
    assert_eq!(machine.usage().recovery_reserve, reserve);
    let durable = machine.committed().unwrap();
    assert_eq!(durable.metadata.frontier, 1);
    assert!(durable.pending.is_empty());
    machine.deliver(2, "probe", FUEL).unwrap();
    assert_eq!(machine.usage().output_records, 0);
    drop(machine);

    let limits = |max_recovery_work| Limits {
        max_recovery_work,
        ..Limits::default()
    };
    // Three empty-prefix fuel refusals each spend one baseline, leaving
    // the desired margin under a cap large enough to publish the seed.
    for (cap, refuses) in [
        (4 * reserve - 1, true),
        (4 * reserve, false),
        (4 * reserve + 1, false),
    ] {
        let (mut empty, reads, frame_len, _, _) = resume(limits(cap));
        for _ in 0..3 {
            assert!(matches!(empty.deliver(2, "b", 20), Err(Error::Fuel { .. })));
        }
        assert_eq!(empty.usage().recovery_spent, 3 * reserve);
        verify_frames(&reads, 3, frame_len);
        if refuses {
            // An entry that reaches the VM would observe cancellation.
            let control = DeliveryControl {
                cancellation: Some(Arc::new(AtomicBool::new(true))),
                ..DeliveryControl::default()
            };
            let result = empty.deliver_controlled(2, "b", 20, control);
            assert!(matches!(result, Err(Error::Capacity("recovery work"))));
            assert_eq!(empty.usage().recovery_spent, 3 * reserve);
            verify_frames(&reads, 0, frame_len);
        } else {
            assert!(matches!(empty.deliver(2, "b", 20), Err(Error::Fuel { .. })));
            assert_eq!(empty.usage().recovery_spent, 4 * reserve);
            verify_frames(&reads, 1, frame_len);
        }
        assert_eq!(empty.usage().replay_executions, 0);
        assert_eq!(empty.usage().inputs, 0);
        let durable = empty.committed().unwrap();
        assert_eq!(durable.metadata.frontier, 1);
        assert!(durable.pending.is_empty());
    }

    let (mut short, reads, frame_len, _, _) = resume(limits(exact - 1));
    assert!(matches!(
        short.deliver(2, "a", FUEL),
        Err(Error::Capacity("extended recovery work"))
    ));
    let short_frames = verify_frames(&reads, 1, frame_len);
    assert_eq!(short.usage().recovery_spent, reserve);
    assert_eq!(short.usage().replay_executions, 0);
    assert_eq!(short.usage().inputs, 0);
    let durable = short.committed().unwrap();
    assert_eq!(durable.metadata.frontier, 1);
    assert!(durable.pending.is_empty());
    drop(short);

    let (mut extra, reads, frame_len, _, _) = resume(limits(exact + 1));
    assert_eq!(extra.deliver(2, "a", FUEL).unwrap(), receipt);
    assert_eq!(extra.usage().recovery_reserve, exact);
    verify_frames(&reads, 0, frame_len);
    assert!(extra.committed().unwrap().pending.is_empty());
    drop(extra);

    let (mut funded, reads, frame_len, _, _) = resume(limits(exact));
    assert_eq!(funded.deliver(2, "a", FUEL).unwrap(), receipt);
    assert_eq!(funded.usage().recovery_reserve, exact);
    assert!(matches!(
        funded.deliver(3, "b", 20),
        Err(Error::Fuel {
            attempted_raw: Some(1_393_944),
            attempted_whole: Some(21),
            last_settled_raw: 1_328_408,
            remaining: 0,
        })
    ));
    let replay_frames = verify_frames(&reads, 1, frame_len);
    let usage = funded.usage();
    assert_eq!(usage.recovery_reserve, exact);
    assert_eq!(usage.recovery_spent, exact);
    assert_eq!(usage.recovery_attempts, 1);
    assert_eq!(usage.replay_executions, 1);
    assert_eq!(usage.replay_raw, u128::from(receipt.raw));
    assert_eq!(usage.replay_gross_raw, 2_658_448);
    assert_eq!(usage.replay_dispatches, 32);
    assert_eq!(usage.inputs, 1);
    assert!(matches!(
        funded.deliver(3, "probe", FUEL),
        Err(Error::Capacity("recovery work"))
    ));
    assert!(reads.frames.borrow().is_empty());
    assert!(funded.committed().unwrap().pending.is_empty());

    funded.publish([2; 16], b"a").unwrap();
    assert_outbox(funded.committed().unwrap(), 2);
    let published_reserve = funded.usage().recovery_reserve;
    let store = reopen(funded.into_store().store, limits(exact));
    let manifest = store.manifest().unwrap();
    let published_frame_len = store.read_small_state().unwrap().len();
    assert_eq!(
        published_reserve,
        reserve_for(&manifest, published_frame_len, b"a".len())
    );
    let mut funded = DeliveryMachine::resume(store, program(), limits(exact)).unwrap();
    assert_eq!(funded.usage().recovery_reserve, published_reserve);
    assert_outbox(funded.committed().unwrap(), 2);
    funded.deliver(3, "probe", FUEL).unwrap();
    funded.publish([3; 16], b"probe").unwrap();
    assert_outbox(funded.committed().unwrap(), 3);

    println!(
        "MEASUREMENT {backend}/{closures} frame={frame_len} resume={resume_frames} abort={abort_frames} short={short_frames} replay={replay_frames} reserve={reserve} exact={exact} published={published_reserve} margins=base-/base/base+/extended-/extended/extended+ raw={} whole={} remaining={} replay_gross={} replay_dispatches={}",
        receipt.raw, receipt.whole, receipt.remaining, usage.replay_gross_raw, usage.replay_dispatches
    );
    (frame_len, reserve, exact)
}

fn assert_outbox(snapshot: PublicationSnapshot, frontier: u64) {
    assert_eq!(snapshot.metadata.frontier, frontier);
    assert_eq!(snapshot.pending.len(), (frontier - 1) as usize);
    for batch in snapshot.pending {
        assert_eq!(batch.effects.len(), 1);
        assert_eq!(batch.effects[0].tag, 7);
        assert_eq!(batch.effects[0].bytes, [41]);
    }
}

#[test]
fn ordinary_restore_reuses_small_state_length() {
    for closures in [0, 32, 512] {
        let memory = observe("memory", closures, |_| MemoryStore::new(), |store, _| store);
        let directory = tempfile::tempdir().unwrap();
        let open = |limits: Limits| {
            let path = directory
                .path()
                .join(format!("{}.db", limits.max_recovery_work));
            SqliteHeapStore::open_publication(&path, program().profile_for(limits)).unwrap()
        };
        let sqlite = observe("sqlite", closures, open, |store, limits| {
            store.close().unwrap();
            open(limits)
        });
        assert_eq!(memory, sqlite);
    }
}

#[test]
fn ordinary_restore_checks_final_manifest() {
    let limits = Limits::default();
    for fault in [ManifestFault::Read, ManifestFault::Token] {
        let reads = Rc::new(Reads::default());
        let observed = Observed {
            store: seed(MemoryStore::new(), limits, 0),
            reads: reads.clone(),
        };
        let assert_fault = |error| {
            match (fault, error) {
                (ManifestFault::Read, Error::Store(StoreError::Io(message))) => {
                    assert_eq!(message, "final manifest");
                }
                (
                    ManifestFault::Token,
                    Error::Store(StoreError::Snapshot(SnapshotError::Corrupt(message))),
                ) => {
                    assert_eq!(message, "native publication head differs from heap");
                }
                (_, error) => panic!("unexpected final manifest failure: {error:?}"),
            }
            assert!(reads.fault.get().is_none());
            assert_eq!(reads.controls.get(), 2);
            assert_eq!(reads.frames.take().len(), 1);
        };
        // A faulty resume consumes its store, so exercise reset first.
        let mut machine = DeliveryMachine::resume(observed, program(), limits).unwrap();
        reads.frames.take();
        reads.controls.set(0);
        reads.fault.set(Some(fault));
        assert_fault(machine.abort().unwrap_err());
        assert!(matches!(
            machine.deliver(2, "a", FUEL),
            Err(Error::Engine("resume required"))
        ));

        let observed = machine.into_store();
        reads.controls.set(0);
        reads.fault.set(Some(fault));
        assert_fault(
            DeliveryMachine::resume(observed, program(), limits)
                .err()
                .unwrap(),
        );
        println!("MANIFEST {fault:?} rejected by abort and resume");
    }

    let reads = Rc::new(Reads::default());
    let observed = Observed {
        store: seed(MemoryStore::new(), limits, 0),
        reads: reads.clone(),
    };
    let frame_len = observed.store.read_small_state().unwrap().len();
    let mut machine = DeliveryMachine::resume(observed, program(), limits).unwrap();
    let durable = machine.committed().unwrap();
    machine.deliver(2, "a", FUEL).unwrap();
    let staged_reserve = machine.usage().recovery_reserve;
    reads.frames.take();
    reads.body_reads.set(0);
    reads.controls.set(0);
    reads.displace_head.set(true);
    assert!(matches!(
        machine.deliver(3, "b", 20),
        Err(Error::Store(StoreError::BaselineMismatch { .. }))
    ));
    assert_eq!(reads.pre_reset_body_reads.get(), Some(0));
    assert!(reads.body_reads.get() > 0);
    verify_frames(&reads, ADOPT_FRAME_READS, frame_len);
    assert_eq!(reads.controls.get(), 3);
    let failed = machine.last_failed_recovery().unwrap();
    assert_eq!(failed.recovery_spent, staged_reserve);
    assert_eq!(failed.recovery_attempts, 1);
    assert_eq!(failed.replay_executions, 0);
    assert_eq!(machine.usage().recovery_spent, 0);
    assert_eq!(machine.committed().unwrap(), durable);
    println!("DISPLACED_HEAD replay_bodies=0 reset_frames={ADOPT_FRAME_READS}");

    reads.controls.set(0);
    reads.truncate_frame.set(true);
    assert!(matches!(
        machine.abort(),
        Err(Error::Store(StoreError::Snapshot(_)))
    ));
    assert_eq!(reads.controls.get(), 1);
    verify_frames(&reads, 1, 0);
    assert!(matches!(
        machine.deliver(2, "a", FUEL),
        Err(Error::Engine("resume required"))
    ));
    let observed = machine.into_store();
    reads.controls.set(0);
    reads.truncate_frame.set(true);
    assert!(matches!(
        DeliveryMachine::resume(observed, program(), limits),
        Err(Error::Store(StoreError::Snapshot(_)))
    ));
    assert_eq!(reads.controls.get(), 1);
    verify_frames(&reads, 1, 0);
    println!("MALFORMED_FRAME rejected by abort and resume");
}
