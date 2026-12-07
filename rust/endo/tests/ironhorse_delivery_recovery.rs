//! Black-box recovery controls for the ordinary native consumer.
#![cfg(feature = "ironhorse-engine")]
#![forbid(unsafe_code)]

use endo::ironhorse_delivery::{DeliveryMachine, Error, Limits, Program};

use ironhorse_snapshot::publication::{
    PublicationCommit, PublicationHead, PublicationMetadata, PublicationProfile,
    PublicationSnapshot,
};
use ironhorse_snapshot::store::{
    CommitVerifier, HeapStore, MemoryStore, StoreError, StoreManifest,
};
use ironhorse_vm::DeliveryControl;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::{atomic::AtomicBool, Arc};
use std::time::Instant;

#[test]
fn a_relink_admission_refusal_keeps_the_staged_prefix_and_its_reservation() {
    let many_new_names = (0..2_000)
        .map(|i| format!("globalThis.admissionBoundaryFreshName{i};"))
        .collect::<String>();
    let entries = [
        (
            "fill_property_ids",
            "for (let i = 0; i < 63000; ++i) {
                    let object = {};
                    object[Symbol()] = 1;
                }
                emit(new Uint8Array([41]));",
        ),
        ("unknown_binding", many_new_names.as_str()),
        ("work_exhaustion", "for (;;) {}"),
    ];
    let fresh = |limits| {
        DeliveryMachine::create(
            MemoryStore::new(),
            Program::compile(&entries, 7).unwrap(),
            limits,
            b"",
        )
        .unwrap()
    };
    let mut probe = fresh(Limits::default());
    probe
        .deliver(1, "fill_property_ids", 1_000_000_000)
        .unwrap();
    let max_recovery_work = probe.usage().recovery_reserve;
    drop(probe);

    let mut machine = fresh(Limits {
        max_recovery_work,
        ..Limits::default()
    });
    machine
        .deliver(1, "fill_property_ids", 1_000_000_000)
        .unwrap();

    let before = machine.usage();
    let refused = machine.deliver(2, "unknown_binding", 100_000);
    assert!(matches!(refused, Err(Error::Rejected("VM entry refused"))));
    let after = machine.usage();
    let next = machine.deliver(2, "work_exhaustion", 20);

    machine.publish([1; 16], b"one").unwrap();
    let committed = machine.committed().unwrap();
    assert_eq!(committed.frontier, 1);
    assert_eq!(committed.pending[0].effects[0].bytes, [41]);
    assert!(matches!(next, Err(Error::Fuel { .. })));
    assert_eq!(after.recovery_attempts, before.recovery_attempts);
    assert_eq!(after.recovery_spent, before.recovery_spent);
}

#[derive(Clone, Copy)]
enum Fault {
    None,
    Replay { fail_restore: bool },
    Write { fail_restore: bool },
    Restore,
}

struct FaultStore {
    inner: MemoryStore,
    fault: Rc<Cell<Fault>>,
}

impl FaultStore {
    fn before_write(&self) -> Result<(), StoreError> {
        if let Fault::Write { fail_restore } = self.fault.get() {
            self.fault.set(if fail_restore {
                Fault::Restore
            } else {
                Fault::None
            });
            return Err(StoreError::Io("fixture write rolled back".into()));
        }
        Ok(())
    }
}

impl HeapStore for FaultStore {
    fn read_publication_metadata(
        &self,
        profile: PublicationProfile,
    ) -> Result<PublicationMetadata, StoreError> {
        match self.fault.get() {
            Fault::None | Fault::Write { .. } => self.inner.read_publication_metadata(profile),
            Fault::Replay { fail_restore } => {
                self.fault.set(if fail_restore {
                    Fault::Restore
                } else {
                    Fault::None
                });
                Err(StoreError::Io("fixture replay metadata unavailable".into()))
            }
            Fault::Restore => Err(StoreError::Io(
                "fixture restore metadata unavailable".into(),
            )),
        }
    }

    fn read_publication(
        &self,
        profile: PublicationProfile,
    ) -> Result<PublicationSnapshot, StoreError> {
        self.inner.read_publication(profile)
    }

    fn commit_publication_verified(
        &mut self,
        publication: &PublicationCommit<'_>,
        verify: &mut CommitVerifier<'_>,
    ) -> Result<(), StoreError> {
        self.before_write()?;
        self.inner.commit_publication_verified(publication, verify)
    }

    fn dispose_publication(
        &mut self,
        profile: PublicationProfile,
        expected: PublicationHead,
        batch: PublicationHead,
        transaction: &[u8],
    ) -> Result<(), StoreError> {
        self.before_write()?;
        self.inner
            .dispose_publication(profile, expected, batch, transaction)
    }

    fn manifest(&self) -> Result<StoreManifest, StoreError> {
        self.inner.manifest()
    }

    fn read_small_state(&self) -> Result<Vec<u8>, StoreError> {
        self.inner.read_small_state()
    }

    fn read_slot_page(&self, page: u32) -> Result<Vec<u8>, StoreError> {
        self.inner.read_slot_page(page)
    }

    fn read_chunk_extent(&self, extent: u32) -> Result<Vec<u8>, StoreError> {
        self.inner.read_chunk_extent(extent)
    }

    fn inventory(&self) -> Result<(Vec<usize>, Vec<usize>), StoreError> {
        self.inner.inventory()
    }

    fn read_free_seg(&self, segment: u32) -> Result<Vec<u8>, StoreError> {
        self.inner.read_free_seg(segment)
    }

    fn page_edges(&self) -> Result<Vec<Vec<u32>>, StoreError> {
        self.inner.page_edges()
    }

    fn commit_verified(&mut self, verify: &mut CommitVerifier<'_>) -> Result<(), StoreError> {
        self.inner.commit_verified(verify)
    }
}

fn recovery_program() -> Program {
    Program::compile(
        &[
            (
                "first",
                "globalThis.count = 41; emit(new Uint8Array([count]));",
            ),
            ("next", "emit(new Uint8Array([++count]));"),
            ("exhaust", "for (;;) {}"),
        ],
        7,
    )
    .unwrap()
}

const FUEL: u64 = 100_000;

fn seeded() -> (DeliveryMachine<FaultStore>, Rc<Cell<Fault>>) {
    let fault = Rc::new(Cell::new(Fault::None));
    let mut machine = DeliveryMachine::create(
        FaultStore {
            inner: MemoryStore::new(),
            fault: fault.clone(),
        },
        recovery_program(),
        Limits::default(),
        b"",
    )
    .unwrap();
    machine.deliver(1, "first", FUEL).unwrap();
    machine.publish([1; 16], b"source/1").unwrap();
    (machine, fault)
}

fn reset_cause(error: Error, fail_restore: bool) -> Error {
    if !fail_restore {
        return error;
    }
    let Error::Recovery { cause, restore } = error else {
        panic!("expected both recovery errors, got {error:?}");
    };
    assert!(matches!(
        *restore,
        Error::Store(StoreError::Io(message)) if message == "fixture restore metadata unavailable"
    ));
    *cause
}

fn verify_recovery(
    mut machine: DeliveryMachine<FaultStore>,
    fault: &Cell<Fault>,
    committed: &PublicationSnapshot,
    fail_restore: bool,
) {
    assert_eq!(machine.usage().inputs, 0);
    assert_eq!(machine.usage().recovery_attempts, 0);
    assert_eq!(machine.usage().recovery_spent, 0);
    assert_eq!(machine.usage().replay_executions, 0);
    if fail_restore {
        fault.set(Fault::None);
        assert!(matches!(
            machine.committed(),
            Err(Error::Engine("resume required"))
        ));
        assert!(matches!(
            machine.deliver(2, "next", FUEL),
            Err(Error::Engine("resume required"))
        ));
        assert!(matches!(
            machine.publish([2; 16], b"unattached"),
            Err(Error::Engine("resume required"))
        ));
        let store = machine.into_store();
        assert_eq!(
            store.read_publication(committed.profile).unwrap(),
            *committed
        );
        machine = DeliveryMachine::resume(store, recovery_program(), Limits::default()).unwrap();
    }
    assert_eq!(machine.committed().unwrap(), *committed);
    assert!(matches!(
        machine.publish([2; 16], b"empty"),
        Err(Error::Rejected("empty group"))
    ));
    machine.deliver(2, "next", FUEL).unwrap();
    machine.publish([3; 16], b"source/2").unwrap();
    let next = machine.committed().unwrap();
    assert_eq!(next.frontier, 2);
    assert_eq!(next.transaction, b"source/2");
    assert_eq!(next.pending.len(), 2);
    assert_eq!(next.pending[0], committed.pending[0]);
    assert_eq!(next.pending[1].effects[0].bytes, [42]);
}

#[test]
fn recovery_read_failure_preserves_both_causes() {
    for fail_restore in [false, true] {
        let (mut machine, fault) = seeded();
        let committed = machine.committed().unwrap();
        machine.deliver(2, "next", FUEL).unwrap();
        let reserve = machine.usage().recovery_reserve;

        fault.set(Fault::Replay { fail_restore });
        let cause = reset_cause(machine.deliver(3, "exhaust", 20).unwrap_err(), fail_restore);
        assert!(matches!(
            cause,
            Error::Store(StoreError::Io(message)) if message == "fixture replay metadata unavailable"
        ));
        let failed = machine.last_failed_recovery().unwrap();
        assert_eq!(failed.inputs, 1);
        assert_eq!(failed.recovery_attempts, 1);
        assert_eq!(failed.recovery_spent, reserve);
        assert_eq!(failed.replay_executions, 0);
        verify_recovery(machine, &fault, &committed, fail_restore);
    }
}

#[test]
fn interruption_and_restore_failures() {
    for cancel in [true, false] {
        for fail_restore in [false, true] {
            let (mut machine, fault) = seeded();
            let committed = machine.committed().unwrap();
            machine.deliver(2, "next", FUEL).unwrap();
            let control = if cancel {
                DeliveryControl {
                    cancellation: Some(Arc::new(AtomicBool::new(true))),
                    ..DeliveryControl::default()
                }
            } else {
                DeliveryControl {
                    deadline: Some(Instant::now()),
                    ..DeliveryControl::default()
                }
            };
            if fail_restore {
                fault.set(Fault::Restore);
            }
            let error = machine
                .deliver_controlled(3, "next", FUEL, control)
                .unwrap_err();
            let cause = reset_cause(error, fail_restore);
            assert!(
                matches!(
                    (cancel, &cause),
                    (true, Error::Cancelled) | (false, Error::TimedOut)
                ),
                "unexpected interruption cause: {cause:?}"
            );
            assert!(machine.last_failed_recovery().is_none());
            verify_recovery(machine, &fault, &committed, fail_restore);
        }
    }
}

#[test]
fn write_and_restore_failures() {
    for disposing in [false, true] {
        for fail_restore in [false, true] {
            let (mut machine, fault) = seeded();
            let committed = machine.committed().unwrap();
            if !disposing {
                machine.deliver(2, "next", FUEL).unwrap();
            }
            fault.set(Fault::Write { fail_restore });
            let error = if disposing {
                machine.dispose(committed.pending[0].proof.committed, b"source/1+ack/1")
            } else {
                machine.publish([2; 16], b"source/2")
            }
            .unwrap_err();
            let cause = reset_cause(error, fail_restore);
            assert!(matches!(
                cause,
                Error::Store(StoreError::Io(message)) if message == "fixture write rolled back"
            ));
            assert!(machine.last_failed_recovery().is_none());
            verify_recovery(machine, &fault, &committed, fail_restore);
        }
    }
}
