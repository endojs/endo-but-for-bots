//! Construct and prune a genuine retired generation beside a populated Map.
use super::{check_outputs, Live, PointWitness, FUNDED};
use crate::{
    authorize_roots, bindings, delivery_limits, publication_request_with_ordinals, read_atom,
};
use ironhorse_snapshot::{
    machine::{checkpoint_publication_to_store, StoreSession},
    publication::{PublicationProfile, Reconciliation},
    store::HeapStore,
};
use ironhorse_store_sqlite::SqliteHeapStore;
use ironhorse_vm::{
    aot::{AuthorizedCombinedScript, ColdVerificationBudget, VerifiedCombinedScript},
    sha256::Sha256,
    DeliveryControl, DeliveryLimits, DeliveryOutcome,
};
use std::{cell::RefCell, path::Path, rc::Rc, time::Instant};

const RETIRE: &str = "closureLiveRetire";
const FILL_ENTRIES: u32 = 64;
const FILLS_PER_COMMIT: usize = 8;
const INITIAL_ENTRIES: u32 = 2;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum PhysicalAction {
    Prepare,
    Prune,
    Run,
}

#[derive(Clone, Copy)]
pub(crate) struct Physical<'a> {
    pub(crate) trust: &'a str,
    pub(crate) action: PhysicalAction,
}

pub(super) fn admits_size(size: u32) -> bool {
    (FILL_ENTRIES..=1_000_000).contains(&size) && size.is_multiple_of(FILL_ENTRIES)
}

pub(super) fn base_frontier(size: u32) -> u64 {
    1 + u64::from(size / FILL_ENTRIES)
}

pub(super) fn base_revision(size: u32) -> u64 {
    1 + (base_frontier(size) - 1).div_ceil(FILLS_PER_COMMIT as u64)
}

pub(super) struct Atoms {
    wires: [Vec<u8>; 1],
    sources: Vec<Vec<u16>>,
}

impl Atoms {
    pub(super) fn load(directory: &Path, trust: &str, remaining: &mut usize) -> Self {
        let wires = [read_atom(
            &directory.join(format!("{RETIRE}.aot")),
            remaining,
        )];
        let sources = bindings(
            &directory.join("indexed-closure-live-history-bindings.bin"),
            trust,
            &wires,
        );
        Self { wires, sources }
    }

    pub(super) fn verify<'a>(
        &'a self,
        budget: &mut ColdVerificationBudget,
    ) -> Vec<VerifiedCombinedScript<'a>> {
        self.wires
            .iter()
            .zip([RETIRE])
            .map(|(wire, name)| {
                budget
                    .verify_combined_script(wire)
                    .unwrap_or_else(|error| panic!("verify {name}: {error:?}"))
            })
            .collect()
    }

    pub(super) fn authorize<'a, 'w>(
        &'a self,
        verified: &'a [VerifiedCombinedScript<'w>],
    ) -> Vec<AuthorizedCombinedScript<'a, 'w>> {
        authorize_roots(verified, &self.sources)
    }
}

pub(super) fn bind(profile: &mut Sha256, size: u32, scripts: &[AuthorizedCombinedScript<'_, '_>]) {
    profile.update(b"ironhorse:closure-live-retired-generation:v1\0");
    profile.update(&base_frontier(size).to_be_bytes());
    profile.update(&FILL_ENTRIES.to_be_bytes());
    profile.update(&(FILLS_PER_COMMIT as u64).to_be_bytes());
    profile.update(&FUNDED.to_be_bytes());
    for script in scripts {
        profile.update(script.verified().artifact_id());
    }
}

pub(super) fn prepare(
    live: &Live<'_, '_, '_>,
    store: Rc<RefCell<SqliteHeapStore>>,
    scripts: &[AuthorizedCombinedScript<'_, '_>],
) {
    let start = Instant::now();
    let profile = live.history.profile;
    let size = live.history.size;
    let base = base_frontier(size);
    let [retire] = scripts else {
        panic!("retired Map construction requires a clear script");
    };
    let (mut session, witness) = live.attach_at(store.clone(), 0, 0);
    let mut fills = live.history.fill.deliveries();
    let limits = DeliveryLimits {
        max_output_bytes: 0,
        max_output_records: 0,
        ..delivery_limits(FUNDED)
    };
    let mut total_raw = 0_u64;
    let mut total_whole = 0_u64;
    let mut total_dispatches = 0_u64;
    let mut max_puts = 0;
    let mut max_map_payload_bytes = 0;
    let mut frontier = 0;
    let mut count = INITIAL_ENTRIES;
    let revision = base_revision(size);
    for commit in 1..=revision {
        let before_write = store.borrow().trial_read_counts();
        let scripts: Vec<_> = if commit == 1 {
            vec![(RETIRE, retire)]
        } else {
            fills
                .by_ref()
                .take(FILLS_PER_COMMIT)
                .map(|script| ("closureObjectFill", script))
                .collect()
        };
        assert!(!scripts.is_empty());
        let first = frontier + 1;
        let mut delivered = Vec::with_capacity(scripts.len());
        for (name, script) in scripts {
            let outcome = session
                .run_indexed_child_delivery(
                    script,
                    limits,
                    DeliveryControl::default(),
                    live.history.catalog.clone(),
                )
                .unwrap_or_else(|error| panic!("prepare retired Map input {first}: {error:?}"))
                .unwrap_or_else(|error| panic!("prepare retired Map delivery {first}: {error:?}"));
            check_outputs(&outcome, &[]);
            total_raw += outcome.receipt.raw;
            total_whole += outcome.receipt.whole;
            total_dispatches += outcome.dispatched;
            frontier += 1;
            if commit != 1 {
                count += if count == INITIAL_ENTRIES {
                    FILL_ENTRIES - INITIAL_ENTRIES
                } else {
                    FILL_ENTRIES
                };
            }
            delivered.push((name, script.verified().artifact_id(), outcome));
        }
        publish(live, &store, &mut session, witness, first, &delivered);
        let after_write = store.borrow().trial_read_counts();
        max_puts = max_puts
            .max(after_write.mutable_row_put_attempts - before_write.mutable_row_put_attempts);
        max_map_payload_bytes = max_map_payload_bytes.max(
            after_write.mutable_write_payload_bytes - before_write.mutable_write_payload_bytes,
        );
        let (headers, inventory) = store.borrow().mutable_map_directory().unwrap();
        let [header] = &headers[..] else {
            panic!("expected one current Map")
        };
        assert_eq!(header.owner, witness.map);
        assert_eq!(header.scope.generation, 1);
        assert_eq!(header.count, count);
        assert_eq!(inventory.rows, u64::from(count + INITIAL_ENTRIES));
        if matches!(commit, 1 | 2) || commit.is_multiple_of(128) || commit == revision {
            println!(
                "closure history prepared frontier={frontier} revision={commit} generation=1 live={count} elapsed_ms={}",
                start.elapsed().as_millis(),
            );
        }
    }
    assert!(fills.next().is_none());
    assert_eq!(frontier, base);
    assert_eq!(count, size);
    println!(
        "closure history complete frontier={base} revision={revision} live={size} retired={INITIAL_ENTRIES} raw={total_raw} whole={total_whole} dispatches={total_dispatches} max_puts={max_puts} max_map_payload_bytes={max_map_payload_bytes} elapsed_ms={}",
        start.elapsed().as_millis(),
    );
    drop(session);
    let snapshot = store.borrow().read_publication(profile).unwrap();
    assert_eq!(snapshot.frontier, base);
    assert_eq!(snapshot.head.revision, revision);
}

fn publish(
    live: &Live<'_, '_, '_>,
    store: &RefCell<SqliteHeapStore>,
    session: &mut StoreSession,
    witness: PointWitness,
    first: u64,
    deliveries: &[(&str, &[u8; 32], DeliveryOutcome)],
) {
    let transaction = witness.transaction(session.machine(), live.history.child);
    let mut store = store.borrow_mut();
    let before = store.read_publication(live.history.profile).unwrap();
    assert!(before.pending.is_empty());
    assert_eq!(transaction, before.transaction);
    let outputs: Vec<_> = deliveries
        .iter()
        .map(|(name, artifact, outcome)| (*name, *artifact, outcome))
        .collect();
    let request = publication_request_with_ordinals(
        &before,
        live.history.profile,
        usize::try_from(first).unwrap(),
        &outputs,
        transaction,
        true,
    );
    let ordinal = before.frontier + request.input_count;
    session.set_cranks(ordinal);
    checkpoint_publication_to_store(session, &live.history.signature, &mut *store, &request)
        .unwrap_or_else(|error| {
            panic!("publish retired Map preparation input {ordinal}: {error:?}")
        });
    let after = store.read_publication(live.history.profile).unwrap();
    assert_eq!(after.frontier, ordinal);
    assert_eq!(after.head.revision, before.head.revision + 1);
    assert_eq!(after.reconcile(&request, true), Reconciliation::Committed);
    assert!(after.pending.is_empty());
}

pub(crate) fn publication_id(ordinal: u64) -> [u8; 16] {
    let mut id = *b"IHLVPHYS\0\0\0\0\0\0\0\0";
    id[8..].copy_from_slice(&ordinal.to_be_bytes());
    id
}

pub(super) fn prune(store: &mut SqliteHeapStore, profile: PublicationProfile, size: u32) {
    let before = store.read_publication(profile).unwrap();
    let manifest = store.manifest().unwrap();
    let directory = store.mutable_map_directory().unwrap();
    assert_eq!(before.frontier, base_frontier(size));
    assert!(before.pending.is_empty());
    let removed = store
        .prune_retired_map_rows(profile, before.head, 1)
        .expect("prune retired Map rows at exact prepared head");
    assert!(removed <= 1);
    assert_eq!(store.read_publication(profile).unwrap(), before);
    assert_eq!(store.manifest().unwrap(), manifest);
    assert_eq!(store.mutable_map_directory().unwrap(), directory);
    println!(
        "closure history pruned frontier={} limit=1 removed={removed}",
        before.frontier
    );
}
