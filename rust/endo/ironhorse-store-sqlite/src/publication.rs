//! Trial-only publication metadata stored in existing SQLite meta rows.
//! The transaction owner supplies a connection already scoped to its
//! read snapshot or writer transaction.

use super::{sql_err, SqliteHeapStore};
use ironhorse_snapshot::publication::{
    DispositionProof, Effect, PendingBatch, PublicationHead, PublicationMetadata,
    PublicationProfile, PublicationProof, PublicationSnapshot,
};
use ironhorse_snapshot::store::{
    CommitToken, StoreError, INDEXED_PUBLICATION_MAX_OUTPUT_BYTES,
    INDEXED_PUBLICATION_MAX_OUTPUT_RECORDS, INDEXED_PUBLICATION_MAX_TRANSACTION_BYTES,
};
use ironhorse_snapshot::SnapshotError;
use rusqlite::{params, Connection, OptionalExtension};

const STATE: &str = "native-publication:fixture-v1:state";
const BATCH: &str = "native-publication:fixture-v1:batch:";

// A bound on application-supplied cursor data plus the fixed proof/control
// fields, independent of the number and sizes of older pending batches.
const MAX_INDEXED_CONTROL_BYTES: usize = INDEXED_PUBLICATION_MAX_TRANSACTION_BYTES + 512;
const MAX_INDEXED_BATCH_BYTES: usize =
    INDEXED_PUBLICATION_MAX_OUTPUT_BYTES + INDEXED_PUBLICATION_MAX_OUTPUT_RECORDS * 12 + 128;

pub(super) fn read_bounded_meta(
    conn: &Connection,
    key: &str,
    max: usize,
) -> Result<Option<Vec<u8>>, StoreError> {
    let bounded: Option<Option<Vec<u8>>> = conn
        .query_row(
            "SELECT CASE WHEN length(value) <= ?2 THEN value END FROM meta WHERE key = ?1",
            params![key, max],
            |row| row.get(0),
        )
        .optional()
        .map_err(sql_err)?;
    bounded.map(|bytes| bytes.ok_or_else(corrupt)).transpose()
}

pub(super) fn read_indexed_metadata(
    conn: &Connection,
) -> Result<Option<PublicationMetadata>, StoreError> {
    read_bounded_meta(conn, STATE, MAX_INDEXED_CONTROL_BYTES)?
        .as_deref()
        .map(decode_metadata)
        .transpose()
}

pub(super) fn check_indexed_outbox(effects: &[Effect]) -> Result<(), StoreError> {
    if effects.len() > INDEXED_PUBLICATION_MAX_OUTPUT_RECORDS
        || !effects
            .iter()
            .try_fold(0usize, |total, effect| {
                total.checked_add(effect.bytes.len())
            })
            .is_some_and(|bytes| bytes <= INDEXED_PUBLICATION_MAX_OUTPUT_BYTES)
    {
        return Err(StoreError::Unsupported("indexed publication outbox limits"));
    }
    Ok(())
}

fn corrupt() -> StoreError {
    StoreError::Snapshot(SnapshotError::Corrupt(
        "malformed native publication metadata",
    ))
}

pub(super) fn exists(conn: &Connection) -> Result<bool, StoreError> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM meta WHERE key = ?1)",
        [STATE],
        |row| row.get(0),
    )
    .map_err(sql_err)
}

pub(super) fn read_metadata(conn: &Connection) -> Result<Option<PublicationMetadata>, StoreError> {
    conn.query_row("SELECT value FROM meta WHERE key = ?1", [STATE], |row| {
        row.get::<_, Vec<u8>>(0)
    })
    .optional()
    .map_err(sql_err)?
    .as_deref()
    .map(decode_metadata)
    .transpose()
}

pub(super) fn read_current_metadata(
    conn: &Connection,
    profile: PublicationProfile,
) -> Result<PublicationMetadata, StoreError> {
    let manifest = SqliteHeapStore::stored_manifest(conn)?.ok_or(StoreError::Empty)?;
    let metadata = read_metadata(conn)?.ok_or(StoreError::Unsupported(
        "legacy store has no native publication state",
    ))?;
    metadata.check_profile(profile)?;
    metadata.check_checkpoint(manifest.token, manifest.cranks)?;
    Ok(metadata)
}

pub(super) fn read_snapshot(
    conn: &Connection,
    profile: PublicationProfile,
) -> Result<PublicationSnapshot, StoreError> {
    let metadata = read_current_metadata(conn, profile)?;
    let pending = read_batches(conn)?;
    for batch in &pending {
        if batch.proof.committed.revision > metadata.head.revision {
            return Err(corrupt());
        }
    }
    Ok(PublicationSnapshot { metadata, pending })
}

fn batch_key(head: PublicationHead) -> String {
    format!("{BATCH}{:016x}", head.revision)
}

fn read_batches(conn: &Connection) -> Result<Vec<PendingBatch>, StoreError> {
    let mut select = conn
        .prepare("SELECT key, value FROM meta WHERE key >= ?1 AND key < ?2 ORDER BY key")
        .map_err(sql_err)?;
    // The prefix ends in ':' and ';' is its next byte in BINARY order.
    let end = format!("{};", BATCH.trim_end_matches(':'));
    let mut rows = select.query(params![BATCH, end]).map_err(sql_err)?;
    let mut pending = Vec::new();
    while let Some(row) = rows.next().map_err(sql_err)? {
        let key: String = row.get(0).map_err(sql_err)?;
        let bytes: Vec<u8> = row.get(1).map_err(sql_err)?;
        let batch = decode_batch(&bytes)?;
        if key != batch_key(batch.proof.committed) {
            return Err(corrupt());
        }
        pending.push(batch);
    }
    Ok(pending)
}

pub(super) fn write_metadata(
    conn: &Connection,
    metadata: &PublicationMetadata,
) -> Result<(), StoreError> {
    let bytes = encode_metadata(metadata);
    conn.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![STATE, bytes],
    )
    .map_err(sql_err)?;
    Ok(())
}

pub(super) fn write_batch(conn: &Connection, batch: &PendingBatch) -> Result<(), StoreError> {
    let key = batch_key(batch.proof.committed);
    conn.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2)",
        params![key, encode_batch(batch)],
    )
    .map_err(sql_err)?;
    Ok(())
}

pub(super) fn marker_pending(conn: &Connection, id: &[u8; 16]) -> Result<bool, StoreError> {
    // The marker is the first fixed-width field of the encoded batch.
    let end = format!("{};", BATCH.trim_end_matches(':'));
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM meta WHERE key >= ?1 AND key < ?2 AND substr(value, 1, 16) = ?3)",
        params![BATCH, end, id],
        |row| row.get(0),
    ).map_err(sql_err)
}

// In the successor the same atomic meta insert/delete updates the unique
// pending-marker index. The partial predicate excludes every control row.
fn marker_probe() -> String {
    format!(
        "SELECT EXISTS(SELECT 1 FROM meta INDEXED BY indexed_publication_by_marker
         WHERE key >= '{BATCH}' AND key < '{end}' AND substr(value, 1, 16) = ?1)",
        end = format_args!("{};", BATCH.trim_end_matches(':')),
    )
}

fn marker_index_definition() -> String {
    let end = format!("{};", BATCH.trim_end_matches(':'));
    format!(
        "CREATE UNIQUE INDEX indexed_publication_by_marker ON meta (substr(value, 1, 16))
         WHERE key >= '{BATCH}' AND key < '{end}'"
    )
}

pub(super) fn create_marker_index(conn: &Connection) -> Result<(), StoreError> {
    conn.execute_batch(&marker_index_definition())
        .map_err(sql_err)
}

pub(super) fn check_marker_index(conn: &Connection) -> Result<(), StoreError> {
    let definition: bool = conn
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM sqlite_schema WHERE type = 'index'
         AND name = 'indexed_publication_by_marker' AND sql = ?1)",
            [marker_index_definition()],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    if !definition {
        return Err(StoreError::Unsupported(
            "invalid indexed publication marker index",
        ));
    }
    Ok(())
}

pub(super) fn indexed_marker_pending(conn: &Connection, id: &[u8; 16]) -> Result<bool, StoreError> {
    conn.query_row(&marker_probe(), [id], |row| row.get(0))
        .map_err(sql_err)
}

pub(super) fn read_batch(
    conn: &Connection,
    batch: PublicationHead,
) -> Result<Option<PendingBatch>, StoreError> {
    let Some(bytes) = read_bounded_meta(conn, &batch_key(batch), MAX_INDEXED_BATCH_BYTES)? else {
        return Ok(None);
    };
    let pending = decode_batch_with_limits(&bytes, true)?;
    if pending.proof.committed != batch {
        return Err(StoreError::Unsupported(
            "native publication batch identity does not match",
        ));
    }
    Ok(Some(pending))
}

pub(super) fn delete_indexed_batch(
    conn: &Connection,
    batch: PublicationHead,
) -> Result<(), StoreError> {
    if read_batch(conn, batch)?.is_none() {
        return Err(StoreError::Unsupported(
            "native publication batch is not pending",
        ));
    }
    conn.execute("DELETE FROM meta WHERE key = ?1", [batch_key(batch)])
        .map_err(sql_err)?;
    Ok(())
}

pub(super) fn delete_batch(conn: &Connection, batch: PublicationHead) -> Result<(), StoreError> {
    let key = batch_key(batch);
    let bytes = conn
        .query_row("SELECT value FROM meta WHERE key = ?1", [&key], |row| {
            row.get::<_, Vec<u8>>(0)
        })
        .optional()
        .map_err(sql_err)?
        .ok_or(StoreError::Unsupported(
            "native publication batch is not pending",
        ))?;
    if decode_batch(&bytes)?.proof.committed != batch {
        return Err(StoreError::Unsupported(
            "native publication batch identity does not match",
        ));
    }
    conn.execute("DELETE FROM meta WHERE key = ?1", [key])
        .map_err(sql_err)?;
    Ok(())
}

fn encode_head(out: &mut Vec<u8>, head: PublicationHead) {
    out.extend_from_slice(&head.heap.0);
    out.extend_from_slice(&head.revision.to_be_bytes());
}

fn encode_proof(out: &mut Vec<u8>, proof: PublicationProof) {
    out.extend_from_slice(&proof.id);
    encode_head(out, proof.expected);
    encode_head(out, proof.committed);
    out.extend_from_slice(&proof.transition_digest);
}

fn encode_bytes(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend_from_slice(&(bytes.len() as u64).to_be_bytes());
    out.extend_from_slice(bytes);
}

fn encode_metadata(metadata: &PublicationMetadata) -> Vec<u8> {
    let mut out = b"M3-fixture-v1".to_vec();
    encode_head(&mut out, metadata.head);
    out.extend_from_slice(&metadata.profile);
    out.extend_from_slice(&metadata.frontier.to_be_bytes());
    encode_bytes(&mut out, &metadata.transaction);
    out.push(u8::from(metadata.last_proof.is_some()));
    if let Some(proof) = metadata.last_proof {
        encode_proof(&mut out, proof);
    }
    out.push(u8::from(metadata.last_disposition.is_some()));
    if let Some(proof) = metadata.last_disposition {
        encode_head(&mut out, proof.expected);
        encode_head(&mut out, proof.committed);
        encode_head(&mut out, proof.batch);
        out.extend_from_slice(&proof.transaction_digest);
    }
    out
}

fn encode_batch(batch: &PendingBatch) -> Vec<u8> {
    let mut out = Vec::new();
    encode_proof(&mut out, batch.proof);
    for effect in &batch.effects {
        out.extend_from_slice(&effect.tag.to_be_bytes());
        encode_bytes(&mut out, &effect.bytes);
    }
    out
}

fn decode_metadata(bytes: &[u8]) -> Result<PublicationMetadata, StoreError> {
    let mut input = Input(bytes.strip_prefix(b"M3-fixture-v1").ok_or_else(corrupt)?);
    let head = input.head()?;
    let profile = input.read()?;
    let frontier = u64::from_be_bytes(input.read()?);
    let transaction = input.bytes()?.to_vec();
    let last_proof = input.optional(Input::proof)?;
    let last_disposition = input.optional(|input| {
        let expected = input.head()?;
        let committed = input.head()?;
        let batch = input.head()?;
        if expected.revision.checked_add(1) != Some(committed.revision)
            || expected.heap != committed.heap
            || batch.revision > expected.revision
            || committed.revision > head.revision
        {
            return Err(corrupt());
        }
        Ok(DispositionProof {
            expected,
            committed,
            batch,
            transaction_digest: input.read()?,
        })
    })?;
    if !input.0.is_empty()
        || (head.revision == 0) != last_proof.is_none()
        || (head.revision == 0) != (frontier == 0)
        || last_proof.is_some_and(|proof| {
            proof.committed.revision > head.revision || proof.committed.heap != head.heap
        })
    {
        return Err(corrupt());
    }
    Ok(PublicationMetadata {
        head,
        profile,
        frontier,
        transaction,
        last_proof,
        last_disposition,
    })
}

fn decode_batch(bytes: &[u8]) -> Result<PendingBatch, StoreError> {
    decode_batch_with_limits(bytes, false)
}

fn decode_batch_with_limits(bytes: &[u8], indexed: bool) -> Result<PendingBatch, StoreError> {
    let mut input = Input(bytes);
    let proof = input.proof()?;
    let mut effects = Vec::new();
    let mut remaining_bytes = INDEXED_PUBLICATION_MAX_OUTPUT_BYTES;
    while !input.0.is_empty() {
        let tag = u32::from_be_bytes(input.read()?);
        let bytes = input.bytes()?;
        if indexed {
            if effects.len() == INDEXED_PUBLICATION_MAX_OUTPUT_RECORDS {
                return Err(corrupt());
            }
            remaining_bytes = remaining_bytes
                .checked_sub(bytes.len())
                .ok_or_else(corrupt)?;
        }
        effects.push(Effect {
            tag,
            bytes: bytes.to_vec(),
        });
    }
    if effects.is_empty() {
        return Err(corrupt());
    }
    Ok(PendingBatch { proof, effects })
}

struct Input<'a>(&'a [u8]);

impl<'a> Input<'a> {
    fn read<const N: usize>(&mut self) -> Result<[u8; N], StoreError> {
        self.take(N)?.try_into().map_err(|_| corrupt())
    }

    fn take(&mut self, count: usize) -> Result<&'a [u8], StoreError> {
        let (field, rest) = self.0.split_at_checked(count).ok_or_else(corrupt)?;
        self.0 = rest;
        Ok(field)
    }

    fn bytes(&mut self) -> Result<&'a [u8], StoreError> {
        let count = usize::try_from(u64::from_be_bytes(self.read()?)).map_err(|_| corrupt())?;
        self.take(count)
    }

    fn head(&mut self) -> Result<PublicationHead, StoreError> {
        let heap = CommitToken(self.read()?);
        let revision = u64::from_be_bytes(self.read()?);
        if heap.is_zero() {
            return Err(corrupt());
        }
        Ok(PublicationHead { heap, revision })
    }

    fn proof(&mut self) -> Result<PublicationProof, StoreError> {
        let id = self.read()?;
        let expected = self.head()?;
        let committed = self.head()?;
        if id == [0; 16]
            || expected.heap == committed.heap
            || expected.revision.checked_add(1) != Some(committed.revision)
        {
            return Err(corrupt());
        }
        Ok(PublicationProof {
            id,
            expected,
            committed,
            transition_digest: self.read()?,
        })
    }

    fn optional<T>(
        &mut self,
        read: impl FnOnce(&mut Self) -> Result<T, StoreError>,
    ) -> Result<Option<T>, StoreError> {
        match self.read()? {
            [0] => Ok(None),
            [1] => read(self).map(Some),
            _ => Err(corrupt()),
        }
    }
}

#[cfg(any(test, feature = "publication-test-hooks"))]
type Fault = fn(bool) -> Result<(), StoreError>;

#[cfg(any(test, feature = "publication-test-hooks"))]
thread_local! {
    static FAULT: std::cell::Cell<Option<Fault>> = const { std::cell::Cell::new(None) };
}

#[cfg(any(test, feature = "publication-test-hooks"))]
pub(super) fn notify_fault(committed: bool) -> Result<(), StoreError> {
    FAULT.with(|fault| fault.get().map_or(Ok(()), |hook| hook(committed)))
}

/// Install a thread-local fault in a disposable transaction-test process.
/// The boolean is false after all writes and true immediately after commit.
#[cfg(feature = "publication-test-hooks")]
pub fn set_publication_test_hook(hook: fn(bool) -> Result<(), StoreError>) {
    FAULT.set(Some(hook));
}

#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "../tests/common/mod.rs"]
mod indexed_test_common;

#[cfg(test)]
mod indexed_tests {
    use super::*;
    use crate::indexed_publication_signature;
    use ironhorse_snapshot::machine::begin_publication_store_session;
    use ironhorse_snapshot::HeapStore;
    use ironhorse_vm::{parse_symbols, Interp};

    fn before_commit(committed: bool) -> Result<(), StoreError> {
        if committed {
            return Ok(());
        }
        Err(StoreError::Io("interrupted bootstrap".into()))
    }

    fn after_commit(committed: bool) -> Result<(), StoreError> {
        if committed {
            return Err(StoreError::Io("lost bootstrap acknowledgement".into()));
        }
        Ok(())
    }

    #[test]
    fn mutable_reattachment_refreshes_geometry_after_an_uncertain_commit() {
        use std::cell::RefCell;
        use std::rc::Rc;

        use crate::mutable_publication_signature;
        use ironhorse_snapshot::machine::{
            bootstrap_mutable_publication, checkpoint_publication_to_store,
            resume_indexed_publication_at,
        };
        use ironhorse_snapshot::publication::{PublicationRequest, Reconciliation};
        use ironhorse_vm::trial_map::{successor::Base, trial_map_key};
        use ironhorse_vm::Slot;

        let dir = indexed_test_common::TempDir::new("mutable-publication-reattach");
        let path = dir.join("history");
        let profile = [0x72; 32];
        let signature = mutable_publication_signature(profile);
        let mut vm = Interp::new();
        let (code, names) =
            ironhorse_compile::compile_atoms("lockdown(); var m = new Map(); m.set(1, 41);")
                .unwrap();
        vm.link_intrinsics(&parse_symbols(&names));
        assert!(vm.run(&code).completed);
        let mut store = SqliteHeapStore::create_mutable_publication(&path, profile).unwrap();
        bootstrap_mutable_publication(vm, &signature, &mut store, profile, b"initial").unwrap();
        let original = store.read_publication_metadata(profile).unwrap();
        let original_manifest = store.manifest().unwrap();
        let store = Rc::new(RefCell::new(store));
        let mut session =
            resume_indexed_publication_at(store.clone(), &signature, &original).unwrap();
        let (code, names) = ironhorse_compile::compile_atoms(
            "var m; var retained = { a: 1, b: 2, c: 3 }; m.set(1, 99);",
        )
        .unwrap();
        let vm = session.machine_mut();
        let code = vm.relink_crank(&code, &parse_symbols(&names)).unwrap();
        assert!(vm.run(&code).completed);
        session.set_cranks(1);
        let request = PublicationRequest {
            expected: original.head,
            profile,
            id: [0x74; 16],
            input_count: 1,
            input_digest: [0x78; 32],
            effects: Vec::new(),
            transaction: b"latest".to_vec(),
        };

        FAULT.set(Some(after_commit));
        let result = checkpoint_publication_to_store(
            &mut session,
            &signature,
            &mut *store.borrow_mut(),
            &request,
        );
        FAULT.set(None);
        assert!(matches!(result, Err(StoreError::PublicationUncertain(_))));
        drop(session);

        // The cache stays at the original head until reconciliation reads
        // a checked durable manifest.
        assert_eq!(store.borrow().mutable_epoch.get(), original_manifest.epoch);
        assert_eq!(
            store.borrow().trial_slot_count.get(),
            original_manifest.slot_count
        );
        let metadata = store.borrow().read_publication_metadata(profile).unwrap();
        let proof = PublicationSnapshot {
            metadata: metadata.clone(),
            pending: Vec::new(),
        };
        assert_eq!(proof.reconcile(&request, true), Reconciliation::Committed);
        let session = resume_indexed_publication_at(store.clone(), &signature, &metadata).unwrap();
        let store = store.borrow();
        let manifest = store.manifest().unwrap();
        assert!(manifest.slot_count > original_manifest.slot_count);
        assert_eq!(store.trial_slot_count.get(), manifest.slot_count);
        let (headers, _) = store.mutable_map_directory().unwrap();
        let base = Base {
            epoch: session.epoch(),
            header: headers[0],
        };
        let key = trial_map_key(Slot::integer(1)).unwrap();
        assert_eq!(
            store.mutable_map_by_key(base, key).unwrap().unwrap().value,
            Slot::integer(99)
        );
    }

    #[test]
    fn indexed_bootstrap_stamp_and_seed_cross_commit_together() {
        let dir = indexed_test_common::TempDir::new("indexed-publication-bootstrap-fault");
        let profile = [0x71; 32];
        for (name, fault, committed) in [
            ("before", before_commit as Fault, false),
            ("after", after_commit as Fault, true),
        ] {
            let path = dir.join(name);
            let mut store = SqliteHeapStore::create_indexed_publication(&path, profile).unwrap();
            let mut vm = Interp::new();
            let (code, names) =
                ironhorse_compile::compile_atoms("lockdown(); var m = new Map(); m.set(1, 41);")
                    .unwrap();
            vm.link_intrinsics(&parse_symbols(&names));
            assert!(vm.run(&code).completed);
            FAULT.set(Some(fault));
            let result = begin_publication_store_session(
                vm,
                &indexed_publication_signature(profile),
                &mut store,
                profile,
                b"initial",
            );
            FAULT.set(None);
            match result {
                Err((_, StoreError::PublicationUncertain(_))) => assert!(committed),
                Err((_, StoreError::Io(_))) => assert!(!committed),
                _ => panic!("unexpected bootstrap result"),
            }
            store.close().unwrap();
            let reopened = SqliteHeapStore::open_indexed_publication(&path, profile);
            if committed {
                let store = reopened.unwrap();
                let state = store.read_publication(profile).unwrap();
                assert_eq!(state.frontier, 0);
                assert_eq!(state.transaction, b"initial");
                assert!(state.pending.is_empty());
                let headers = store.trial_map_headers().unwrap();
                assert_eq!(headers.len(), 1);
                assert_eq!(headers[0].count, 1);
                assert_eq!(store.manifest().unwrap().token, state.head.heap);
            } else {
                assert!(reopened.is_err());
            }
        }
    }
}
