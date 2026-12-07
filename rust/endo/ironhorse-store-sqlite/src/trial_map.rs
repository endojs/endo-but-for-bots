//! Writer-exclusive SQLite layout for the opt-in native Map pilot.

use std::cell::{Cell, RefCell};

use ironhorse_snapshot::store::{
    encoded_slot_targets, free_seg_count, free_seg_len, slot_page_len, validate_store_content,
    CommitTokenSource, IndexedSlotChange, RandomTokens,
};
use ironhorse_snapshot::store_sections::{section_hash, SmallSection};
use ironhorse_snapshot::{
    decode_slot, encode_slot, HeapStore, Signature, SmallState, StoreError, StoreManifest,
    SLOTS_PER_PAGE, SLOT_RECORD_BYTES,
};
use ironhorse_vm::trial_map::{
    trial_map_key, trial_map_value_allowed, TrialMapHeader, TrialMapKey, TrialMapRow,
    TrialMapUpdate,
};
use ironhorse_vm::{Kind, Payload};
use rusqlite::{params, Connection, OptionalExtension, StatementStatus};

use super::{sql_err, SqliteHeapStore, META_MANIFEST};

pub fn trial_signature() -> Signature {
    Signature::new("ironhorse-m4-map-v1")
}

#[derive(Clone, Copy, Debug, Default)]
pub struct TrialReadCounts {
    pub key_reads: u64,
    /// Includes mutable inclusive and strict-neighbor queries, including misses.
    pub order_reads: u64,
    pub mutable_order_projections: u64,
    pub rows: u64,
    /// VM instructions for Map seeks/order, header enumeration, and indexed slot queries.
    pub vm_steps: u64,
    /// SQLite full-scan steps in the same statement scope as `vm_steps`.
    pub full_scan_steps: u64,
    pub trace_rows: u64,
    pub header_rows: u64,
    pub array: ArrayReadCounts,
    pub slot_records: u64,
    /// SQLite statements executed to retrieve exact slot bodies.
    pub slot_record_queries: u64,
    pub slot_record_vm_steps: u64,
    /// Statements and canonical records returned by bounded owner-restore batches.
    pub slot_record_batch_queries: u64,
    pub slot_record_batch_rows: u64,
    /// Logical width of returned slot locators used to validate a batch.
    pub slot_record_batch_key_bytes: u64,
    /// Old canonical records verified during incremental page writes (included in slot_records).
    pub slot_patch_records: u64,
    pub slot_pages: u64,
    pub slot_projection_rows: u64,
    /// Attempted reference locator checks, including invalid geometry and failed SQL.
    pub slot_kind_reads: u64,
    /// Returned kind/free projections, separate from complete slot records.
    pub slot_kind_projections: u64,
    pub slot_record_update_attempts: u64,
    pub chunk_extents: u64,
    pub free_segments_read: u64,
    pub free_segment_bytes_read: u64,
    pub free_membership_probes: u64,
    pub free_segment_memberships_read: u64,
    /// SQL rows affected by completed membership synchronizations, including ones
    /// whose enclosing checkpoint later rolls back.
    pub free_membership_rows_inserted: u64,
    pub free_membership_rows_deleted: u64,
    pub header_update_attempts: u64,
    pub entry_update_attempts: u64,
    pub owner_retire_attempts: u64,
    pub mutable_row_delete_attempts: u64,
    pub mutable_row_put_attempts: u64,
    pub mutable_control_update_attempts: u64,
    /// Attempted mutable Map header and row payload, excluding SQL framing and control writes.
    pub mutable_write_payload_bytes: u64,
    pub logical_bytes: u64,
}

/// Ordinary Array projection SELECTs. Row counts include repeated reads.
#[derive(Clone, Copy, Debug, Default)]
pub struct ArrayReadCounts {
    pub proof_queries: u64,
    pub proof_rows: u64,
    pub proof_bytes: u64,
    pub proof_summary_rows: u64,
    pub proof_summary_bytes: u64,
    pub header_rows: u64,
    pub reference_rows: u64,
    pub item_rows: u64,
    /// Logical widths of header, summary, and item columns returned to Rust.
    pub logical_bytes: u64,
    pub directory_queries: u64,
    pub scalar_queries: u64,
    pub owner_queries: u64,
    pub aggregate_queries: u64,
    /// Items matched by the truncation count and reference-grouping queries.
    pub aggregate_items: u64,
    pub vm_steps: u64,
    pub full_scan_steps: u64,
}

/// Rows transferred to Rust. Widths describe logical column bytes, excluding
/// SQLite record framing, pager reads, and WAL traffic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrialReadAccess {
    SmallSection {
        id: u32,
        bytes: usize,
    },
    Header {
        owner: u32,
        bytes: usize,
    },
    MapRow {
        owner: u32,
        ordinal: u32,
        bytes: usize,
    },
    MutableRow {
        owner: u32,
        ordinal: u64,
        bytes: usize,
    },
    MutableOrder {
        owner: u32,
        ordinal: u64,
        bytes: usize,
    },
    SlotKind {
        index: u32,
    },
    SlotRecord {
        index: u32,
        bytes: usize,
    },
    SlotPage {
        page: u32,
        bytes: usize,
    },
    SlotProjections {
        page: u32,
        rows: usize,
        bytes: usize,
    },
    SlotPageLength {
        page: u32,
    },
    ChunkExtent {
        extent: u32,
        bytes: usize,
    },
    FreeSegment {
        segment: u32,
        bytes: usize,
    },
    FreeMembership {
        slot: u32,
    },
    FreeSegmentMemberships {
        segment: u32,
        rows: usize,
    },
}

pub(crate) fn has_layout(conn: &Connection) -> Result<bool, StoreError> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema
         WHERE name IN ('trial_map_header', 'trial_map_row', 'trial_slot_record', 'trial_free_slot'))",
        [],
        |row| row.get(0),
    )
    .map_err(sql_err)
}

const MAP_KEY_INDEX: &str = "CREATE UNIQUE INDEX trial_map_by_key ON trial_map_row (owner, key)";
const FREE_SEGMENT_INDEX: &str = "CREATE INDEX trial_free_by_segment ON trial_free_slot (seg)";
const TRIAL_FIXTURE_SCHEMA: u32 = 38;

pub(crate) fn check_index_definition(
    conn: &Connection,
    name: &str,
    definition: &str,
) -> Result<(), StoreError> {
    let expected: bool = conn
        .query_row(
            "SELECT EXISTS (SELECT 1 FROM sqlite_schema WHERE type='index' AND name=?1 AND sql=?2)",
            params![name, definition],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    if !expected {
        return Err(StoreError::Unsupported(
            "invalid native Map index definition",
        ));
    }
    Ok(())
}

pub(crate) fn check_fixture_format(
    conn: &Connection,
    manifest: &StoreManifest,
) -> Result<(), StoreError> {
    ironhorse_snapshot::store::check_open_gates(manifest, &trial_signature())?;
    if manifest.store_schema != TRIAL_FIXTURE_SCHEMA {
        return Err(StoreError::Unsupported(
            "unexpected native Map fixture envelope",
        ));
    }
    check_layout(conn, manifest, false)
}

/// Shared physical layout check after admission to the caller's envelope.
pub(crate) fn check_layout(
    conn: &Connection,
    manifest: &StoreManifest,
    paired_publication: bool,
) -> Result<(), StoreError> {
    let table_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_schema WHERE type = 'table'
         AND name IN ('trial_map_header', 'trial_map_row', 'trial_slot_record', 'trial_free_slot')",
            [],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    if table_count != 4 || super::publication::exists(conn)? != paired_publication {
        return Err(StoreError::Unsupported(
            "incomplete or mixed native Map fixture",
        ));
    }
    if paired_publication {
        check_index_definition(conn, "trial_map_by_key", MAP_KEY_INDEX)?;
    }
    // Preparing the forced lookup checks its index without inspecting entries.
    conn.prepare(
        "SELECT ordinal FROM trial_map_row INDEXED BY trial_map_by_key
         WHERE owner = ?1 AND key = ?2",
    )
    .map_err(sql_err)?;
    check_projection_layout(conn, manifest, paired_publication)
}

pub(crate) fn check_projection_layout(
    conn: &Connection,
    manifest: &StoreManifest,
    check_index: bool,
) -> Result<(), StoreError> {
    if check_index {
        check_index_definition(conn, "trial_free_by_segment", FREE_SEGMENT_INDEX)?;
    }
    conn.prepare("SELECT slot, kind, bytes, page_targets FROM trial_slot_record WHERE slot = ?1")
        .map_err(|_| StoreError::Unsupported("incomplete native Map slot index"))?;
    conn.prepare(
        "SELECT slot FROM trial_free_slot INDEXED BY trial_free_by_segment WHERE seg = ?1",
    )
    .map_err(sql_err)?;
    conn.prepare("SELECT target FROM edge_pairs INDEXED BY edge_pairs_by_page WHERE page = ?1")
        .map_err(sql_err)?;
    conn.prepare("SELECT page, targets FROM page_edges WHERE page = ?1")
        .map_err(sql_err)?;
    if !super::edge_pairs_current(conn, manifest.epoch)? {
        return Err(StoreError::Unsupported(
            "native Map fixture edge index is stale",
        ));
    }
    Ok(())
}

pub(crate) fn create_layout(conn: &Connection) -> Result<(), StoreError> {
    conn.execute_batch(&format!(
            "CREATE TABLE trial_map_header (
               owner INTEGER PRIMARY KEY, entry_count INTEGER NOT NULL, table_length INTEGER NOT NULL
             );
             CREATE TABLE trial_map_row (
               owner INTEGER NOT NULL REFERENCES trial_map_header(owner),
               ordinal INTEGER NOT NULL, key BLOB NOT NULL CHECK (length(key) = 9),
               key_slot BLOB NOT NULL CHECK (length(key_slot) = 20),
               value_slot BLOB NOT NULL CHECK (length(value_slot) = 20),
               PRIMARY KEY (owner, ordinal)
             ) WITHOUT ROWID;
             {MAP_KEY_INDEX};",
        )).map_err(sql_err)?;
    create_projection_layout(conn)
}

pub(crate) fn create_projection_layout(conn: &Connection) -> Result<(), StoreError> {
    conn.execute_batch(&format!(
        "CREATE TABLE trial_slot_record (
               slot INTEGER PRIMARY KEY,
               kind INTEGER NOT NULL CHECK (kind BETWEEN 0 AND 255),
               bytes BLOB NOT NULL CHECK (length(bytes) = 20),
               page_targets BLOB NOT NULL CHECK (length(page_targets) IN (0, 4, 8))
             );
             CREATE TABLE trial_free_slot (slot INTEGER PRIMARY KEY, seg INTEGER NOT NULL);
             {FREE_SEGMENT_INDEX};",
    ))
    .map_err(sql_err)
}

pub(crate) fn seed_maps(conn: &Connection, state: &mut SmallState) -> Result<usize, StoreError> {
    let maps = std::mem::take(&mut state.collections);
    let mut count = 0;
    {
        let mut put_header = conn.prepare(
                "INSERT INTO trial_map_header (owner, entry_count, table_length) VALUES (?1, ?2, ?3)",
            ).map_err(sql_err)?;
        let mut put_row = conn
            .prepare(
                "INSERT INTO trial_map_row (owner, ordinal, key, key_slot, value_slot)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
            )
            .map_err(sql_err)?;
        let mut key_slot = Vec::with_capacity(SLOT_RECORD_BYTES);
        let mut value_slot = Vec::with_capacity(SLOT_RECORD_BYTES);
        for map in maps {
            // The ordinary COLL section still holds unrelated maps/sets.
            if map.kind != 0 || map.entries.is_empty() {
                state.collections.push(map);
                continue;
            }
            put_header
                .execute(params![map.owner, map.entries.len(), map.table_length])
                .map_err(sql_err)?;
            for (ordinal, (key, value)) in map.entries.into_iter().enumerate() {
                let canonical = trial_map_key(key).ok_or_else(bad_row)?;
                if !key.next.is_null() || !value.next.is_null() || !trial_map_value_allowed(value) {
                    return Err(bad_row());
                }
                key_slot.clear();
                value_slot.clear();
                encode_slot(&key, &mut key_slot);
                encode_slot(&value, &mut value_slot);
                put_row
                    .execute(params![map.owner, ordinal, canonical, key_slot, value_slot])
                    .map_err(sql_err)?;
                count += 1;
            }
        }
    }
    if count == 0 {
        return Err(StoreError::Unsupported(
            "fixture contains no indexable strong Map",
        ));
    }
    Ok(count)
}

pub(crate) fn seed_slot_pages(
    conn: &Connection,
    pages: &[(u32, Vec<u8>)],
) -> Result<(), StoreError> {
    let mut put = conn.prepare(
        "INSERT INTO trial_slot_record (slot, kind, bytes, page_targets) VALUES (?1, ?2, ?3, ?4)"
    ).map_err(sql_err)?;
    for (page, bytes) in pages {
        put_slot_page(&mut put, *page, bytes)?;
    }
    Ok(())
}

pub(crate) fn record_status(store: &SqliteHeapStore, statement: &rusqlite::Statement<'_>) {
    store.trial_diagnostics().record_status(statement);
}

pub(crate) fn headers(store: &SqliteHeapStore) -> Result<Vec<TrialMapHeader>, StoreError> {
    let mut statement = store
        .conn
        .prepare("SELECT owner, entry_count, table_length FROM trial_map_header ORDER BY owner")
        .map_err(sql_err)?;
    let mut headers = Vec::new();
    {
        let mut rows = statement.query([]).map_err(sql_err)?;
        while let Some(row) = rows.next().map_err(sql_err)? {
            let header = TrialMapHeader {
                owner: row.get(0).map_err(sql_err)?,
                count: row.get(1).map_err(sql_err)?,
                table_length: row.get(2).map_err(sql_err)?,
            };
            observe_header(store, header)?;
            headers.push(header);
        }
    }
    // Header enumeration is separate from Map-entry probes. Count its VM
    // work and full scans so an open cannot hide a directory sweep.
    record_status(store, &statement);
    Ok(headers)
}

fn observe_header(store: &SqliteHeapStore, header: TrialMapHeader) -> Result<(), StoreError> {
    store.record_trial_access(TrialReadAccess::Header {
        owner: header.owner,
        bytes: 12,
    });
    if header.owner == 0 || header.owner >= store.trial_slot_count.get() {
        return Err(bad_row());
    }
    Ok(())
}

fn read_header(store: &SqliteHeapStore, owner: u32) -> Result<TrialMapHeader, StoreError> {
    let mut statement = store
        .conn
        .prepare_cached("SELECT entry_count, table_length FROM trial_map_header WHERE owner = ?1")
        .map_err(sql_err)?;
    let result = statement
        .query_row(params![owner], |row| {
            Ok(TrialMapHeader {
                owner,
                count: row.get(0)?,
                table_length: row.get(1)?,
            })
        })
        .optional();
    record_status(store, &statement);
    let header = result
        .map_err(sql_err)?
        .ok_or(StoreError::MissingRow("trial map header", owner))?;
    observe_header(store, header)?;
    Ok(header)
}

pub(crate) fn read_slot_record(store: &SqliteHeapStore, index: u32) -> Result<Vec<u8>, StoreError> {
    let mut statement = store
        .conn
        .prepare_cached("SELECT bytes FROM trial_slot_record WHERE slot = ?1")
        .map_err(sql_err)?;
    let result: Option<Vec<u8>> = statement
        .query_row(params![index], |row| row.get(0))
        .optional()
        .map_err(sql_err)?;
    store.trial_diagnostics().record_slot_query(&statement);
    let bytes = result.ok_or(StoreError::MissingRow("slot record", index))?;
    store.record_trial_access(TrialReadAccess::SlotRecord {
        index,
        bytes: bytes.len(),
    });
    check_slot_record_width(&bytes)?;
    Ok(bytes)
}

fn check_slot_record_width(bytes: &[u8]) -> Result<(), StoreError> {
    if bytes.len() != SLOT_RECORD_BYTES {
        return Err(StoreError::Snapshot(
            ironhorse_snapshot::SnapshotError::Corrupt(
                "sqlite: invalid native Map slot record length",
            ),
        ));
    }
    Ok(())
}

pub(crate) fn read_slot_records(
    store: &SqliteHeapStore,
    indices: &[u32],
) -> Result<Vec<Vec<u8>>, StoreError> {
    match indices {
        [] => return Ok(Vec::new()),
        [index] => return Ok(vec![read_slot_record(store, *index)?]),
        _ => {}
    }
    if indices.len() > ironhorse_vm::value::RESTORE_SLOT_BATCH
        || indices.windows(2).any(|pair| pair[0] >= pair[1])
    {
        // The public trait also accepts arbitrary ordering, repeats, and
        // larger requests. Keep its scalar semantics outside restore batches.
        return indices
            .iter()
            .map(|&index| read_slot_record(store, index))
            .collect();
    }

    // Use independent primary-key seeks. Compound result order is not
    // assumed, and a missing or duplicate key cannot shift the following
    // records onto the wrong owners. Cache by bounded batch width.
    const SEEK: &str = "SELECT slot, bytes FROM trial_slot_record WHERE slot = ?";
    let sql = std::iter::repeat_n(SEEK, indices.len())
        .collect::<Vec<_>>()
        .join(" UNION ALL ");
    let mut statement = store.conn.prepare_cached(&sql).map_err(sql_err)?;
    let diagnostics = store.trial_diagnostics();
    let mut counts = store.trial_counts.get();
    counts.slot_record_batch_queries += 1;
    store.trial_counts.set(counts);
    let records = (|| {
        let mut rows = statement
            .query(rusqlite::params_from_iter(indices))
            .map_err(sql_err)?;
        let mut records: Vec<_> = (0..indices.len()).map(|_| None).collect();
        while let Some(row) = rows.next().map_err(sql_err)? {
            let index: u32 = row.get(0).map_err(sql_err)?;
            let offset = indices.binary_search(&index).map_err(|_| bad_row())?;
            if records[offset].is_some() {
                return Err(bad_row());
            }
            records[offset] = Some(row.get::<_, Vec<u8>>(1).map_err(sql_err).and_then(|bytes| {
                let mut counts = store.trial_counts.get();
                counts.slot_record_batch_rows += 1;
                counts.slot_record_batch_key_bytes += 4;
                counts.logical_bytes += 4;
                store.trial_counts.set(counts);
                diagnostics.record_access(TrialReadAccess::SlotRecord {
                    index,
                    bytes: bytes.len(),
                });
                check_slot_record_width(&bytes)?;
                Ok(bytes)
            }));
        }
        records
            .into_iter()
            .zip(indices)
            .map(|(record, &index)| {
                record.unwrap_or_else(|| Err(StoreError::MissingRow("slot record", index)))
            })
            .collect()
    })();
    diagnostics.record_slot_query(&statement);
    records
}

pub(crate) fn slot_page_byte_len(store: &SqliteHeapStore, page: u32) -> Result<usize, StoreError> {
    if !store.trial_maps {
        store.manifest()?;
    }
    let mut statement = store
        .conn
        .prepare_cached("SELECT length(bytes) FROM slot_pages WHERE page = ?1")
        .map_err(sql_err)?;
    let result = statement
        .query_row(params![page], |row| row.get(0))
        .optional()
        .map_err(sql_err)?;
    if store.trial_maps {
        record_status(store, &statement);
        if result.is_some() {
            store.record_trial_access(TrialReadAccess::SlotPageLength { page });
        }
    }
    result.ok_or(StoreError::MissingRow("slot page", page))
}

/// Write admitted touched slots to existing canonical rows. The caller has
/// already matched the predecessor under this transaction. SQLite owns any
/// relocation needed by a resize and exposes only the requested old records.
pub(crate) fn patch_slot_pages(
    tx: &rusqlite::Transaction<'_>,
    pages: &[u32],
    slots: &[IndexedSlotChange],
    previous_count: u32,
    next_count: u32,
    diagnostics: TrialDiagnostics<'_>,
) -> Result<(), StoreError> {
    // A live slot arena reuses freed slots and only grows its high-water mark.
    // Full-page batches keep their existing geometry rules.
    if next_count < previous_count {
        return Err(StoreError::Unsupported(
            "indexed slot page patch shrinks the arena",
        ));
    }
    for changes in slots.chunk_by(|a, b| a.index / SLOTS_PER_PAGE == b.index / SLOTS_PER_PAGE) {
        let page = changes[0].index / SLOTS_PER_PAGE;
        if pages.binary_search(&page).is_err() {
            continue;
        }
        let old_bytes = slot_page_len(previous_count, page) * SLOT_RECORD_BYTES;
        let new_bytes = slot_page_len(next_count, page) * SLOT_RECORD_BYTES;
        if old_bytes < new_bytes {
            let mut resize = tx
                .prepare_cached(
                    "UPDATE slot_pages SET bytes = CAST(bytes || zeroblob(?3 - ?2) AS BLOB)
                     WHERE page = ?1 AND length(bytes) = ?2",
                )
                .map_err(sql_err)?;
            let rows = resize
                .execute(params![page, old_bytes, new_bytes])
                .map_err(sql_err)?;
            diagnostics.record_status(&resize);
            if rows != 1 {
                return Err(StoreError::SummaryMismatch { page });
            }
        }

        let mut blob = tx
            .blob_open(
                rusqlite::DatabaseName::Main,
                "slot_pages",
                "bytes",
                i64::from(page),
                false,
            )
            .map_err(sql_err)?;
        if blob.len() != new_bytes {
            return Err(StoreError::RowLength {
                kind: "slot page",
                index: page,
                expected: new_bytes,
                found: blob.len(),
            });
        }
        for slot in changes {
            let offset = (slot.index % SLOTS_PER_PAGE) as usize * SLOT_RECORD_BYTES;
            if let Some(targets) = &slot.previous_targets {
                let mut old = [0; SLOT_RECORD_BYTES];
                blob.read_at_exact(&mut old, offset).map_err(sql_err)?;
                diagnostics.record_slot_patch(slot.index, old.len());
                if encoded_slot_targets(page, &old)? != *targets {
                    return Err(StoreError::SummaryMismatch { page });
                }
            }
            blob.write_at(&slot.bytes, offset).map_err(sql_err)?;
        }
        blob.close().map_err(sql_err)?;
    }
    Ok(())
}

pub(crate) fn indexed_slot_projections(
    store: &SqliteHeapStore,
    page: u32,
    record_count: usize,
) -> Result<(Vec<u32>, Vec<Vec<u32>>), StoreError> {
    let mut summary = store
        .conn
        .prepare_cached("SELECT targets FROM page_edges WHERE page = ?1")
        .map_err(sql_err)?;
    let targets: Vec<u8> = summary
        .query_row(params![page], |row| row.get(0))
        .optional()
        .map_err(sql_err)?
        .ok_or(StoreError::MissingRow("page edges", page))?;
    record_status(store, &summary);
    let mut bytes = targets.len();
    let targets = decode_targets(page, &targets)?;

    let mut statement = store
        .conn
        .prepare_cached(
            "SELECT slot, page_targets FROM trial_slot_record
             WHERE slot >= ?1 AND slot < ?2 ORDER BY slot",
        )
        .map_err(sql_err)?;
    let start = u64::from(page) * u64::from(SLOTS_PER_PAGE);
    let mut query = statement
        .query(params![start, start + record_count as u64])
        .map_err(sql_err)?;
    let mut projections = Vec::with_capacity(record_count);
    while let Some(row) = query.next().map_err(sql_err)? {
        let slot: u32 = row.get(0).map_err(sql_err)?;
        let expected = start + projections.len() as u64;
        if u64::from(slot) != expected {
            return Err(StoreError::MissingRow("slot projection", expected as u32));
        }
        let raw = row
            .get_ref(1)
            .map_err(sql_err)?
            .as_blob()
            .map_err(|_| bad_row())?;
        // A Slot projects at most its next link and one reference payload.
        if raw.len() > 8 {
            return Err(StoreError::SummaryMismatch { page });
        }
        bytes += 4 + raw.len();
        projections.push(decode_targets(page, raw)?);
    }
    drop(query);
    record_status(store, &statement);
    store.record_trial_access(TrialReadAccess::SlotProjections {
        page,
        rows: projections.len(),
        bytes,
    });
    Ok((targets, projections))
}

fn decode_targets(page: u32, bytes: &[u8]) -> Result<Vec<u32>, StoreError> {
    if bytes.len() % 4 != 0 {
        return Err(StoreError::SummaryMismatch { page });
    }
    Ok(bytes
        .chunks_exact(4)
        .map(|chunk| u32::from_be_bytes(chunk.try_into().expect("four-byte target")))
        .collect())
}

pub(crate) fn sync_slot_records(
    conn: &Connection,
    changes: &[IndexedSlotChange],
    previous_slot_count: u32,
    slot_count: u32,
) -> Result<(), StoreError> {
    if !changes.is_empty() {
        let mut put = conn
            .prepare_cached(
                "INSERT INTO trial_slot_record (slot, kind, bytes, page_targets) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(slot) DO UPDATE SET kind = excluded.kind, bytes = excluded.bytes,
                                                 page_targets = excluded.page_targets",
            )
            .map_err(sql_err)?;
        for change in changes {
            put_slot_record(
                &mut put,
                u64::from(change.index),
                &change.bytes,
                &change.targets,
            )?;
        }
    }
    if slot_count < previous_slot_count {
        conn.execute(
            "DELETE FROM trial_slot_record WHERE slot >= ?1",
            params![slot_count],
        )
        .map_err(sql_err)?;
    }
    Ok(())
}

fn put_slot_record(
    put: &mut rusqlite::Statement<'_>,
    slot: u64,
    bytes: &[u8],
    targets: &[u32],
) -> Result<(), StoreError> {
    let targets: Vec<u8> = targets.iter().flat_map(|p| p.to_be_bytes()).collect();
    put.execute(params![slot, bytes[0], bytes, targets])
        .map_err(sql_err)?;
    Ok(())
}

fn put_slot_page(
    put: &mut rusqlite::Statement<'_>,
    page: u32,
    bytes: &[u8],
) -> Result<(), StoreError> {
    if bytes.len() % SLOT_RECORD_BYTES != 0 {
        return Err(StoreError::Snapshot(
            ironhorse_snapshot::SnapshotError::Corrupt("sqlite: malformed native Map slot page"),
        ));
    }
    let start = u64::from(page) * u64::from(SLOTS_PER_PAGE);
    for (offset, bytes) in bytes.chunks_exact(SLOT_RECORD_BYTES).enumerate() {
        let targets = encoded_slot_targets(page, bytes)?;
        put_slot_record(put, start + offset as u64, bytes, &targets)?;
    }
    Ok(())
}

pub(crate) fn sync_free_slots(
    conn: &Connection,
    segments: &[(u32, Vec<u8>)],
    old_free_len: u32,
    free_len: u32,
    slot_count: u32,
    counts: &Cell<TrialReadCounts>,
) -> Result<(), StoreError> {
    let segment_count = free_seg_count(free_len);
    let mut deleted = 0;
    let mut inserted = 0;
    if segment_count < free_seg_count(old_free_len) {
        deleted += conn
            .execute(
                "DELETE FROM trial_free_slot INDEXED BY trial_free_by_segment WHERE seg >= ?1",
                params![segment_count],
            )
            .map_err(sql_err)?;
    }
    if !segments.is_empty() {
        // Remove every replaced segment first. A free index can move
        // between segments as the free directory shrinks or compacts.
        let mut remove = conn
            .prepare_cached(
                "DELETE FROM trial_free_slot INDEXED BY trial_free_by_segment WHERE seg = ?1",
            )
            .map_err(sql_err)?;
        for (seg, _) in segments {
            deleted += remove.execute(params![seg]).map_err(sql_err)?;
        }
        let mut put = conn
            .prepare_cached("INSERT INTO trial_free_slot (slot, seg) VALUES (?1, ?2)")
            .map_err(sql_err)?;
        for (seg, bytes) in segments {
            inserted += put_free_segment(&mut put, *seg, bytes, slot_count)?;
        }
    }
    let mut measured = counts.get();
    measured.free_membership_rows_inserted += inserted as u64;
    measured.free_membership_rows_deleted += deleted as u64;
    counts.set(measured);
    Ok(())
}

pub(crate) fn committed_slot_is_free(
    store: &SqliteHeapStore,
    slot: u32,
) -> Result<bool, StoreError> {
    let mut stmt = store
        .conn
        .prepare_cached("SELECT EXISTS (SELECT 1 FROM trial_free_slot WHERE slot = ?1)")
        .map_err(sql_err)?;
    let result = stmt.query_row([slot], |row| row.get(0)).map_err(sql_err);
    record_status(store, &stmt);
    store.record_trial_access(TrialReadAccess::FreeMembership { slot });
    result
}

pub(crate) fn read_verified_free_segment(
    store: &SqliteHeapStore,
    segment: u32,
    expected: usize,
) -> Result<Vec<u32>, StoreError> {
    read_free_segment_with_projection(store, segment, expected, store.trial_slot_count.get())
}

fn read_free_segment_with_projection(
    store: &SqliteHeapStore,
    segment: u32,
    expected: usize,
    slot_count: u32,
) -> Result<Vec<u32>, StoreError> {
    if expected == 0 || expected > ironhorse_snapshot::store::FREE_SEG_ENTRIES as usize {
        return Err(bad_row());
    }
    let bytes = store.read_free_seg_exact(segment, 4 * expected)?;
    let order: Vec<u32> = bytes
        .chunks_exact(4)
        .map(|entry| u32::from_be_bytes(entry.try_into().expect("four-byte slot ID")))
        .collect();
    if order.iter().any(|&slot| slot == 0 || slot >= slot_count) {
        return Err(bad_row());
    }
    // The covering index stores (segment, slot/rowid). Comparing its bounded,
    // unique sequence with a sorted copy checks membership while retaining LIFO order.
    let mut sorted = order.clone();
    sorted.sort_unstable();
    let mut stmt = store
        .conn
        .prepare_cached(
            "SELECT slot FROM trial_free_slot INDEXED BY trial_free_by_segment
         WHERE seg = ?1 ORDER BY slot LIMIT ?2",
        )
        .map_err(sql_err)?;
    let mut count = 0;
    let result = (|| {
        let mut rows = stmt
            .query(params![segment, expected + 1])
            .map_err(sql_err)?;
        while let Some(row) = rows.next().map_err(sql_err)? {
            let index = count;
            count += 1;
            if sorted.get(index) != Some(&row.get::<_, u32>(0).map_err(sql_err)?) {
                return Err(bad_row());
            }
        }
        if count != expected {
            return Err(bad_row());
        }
        Ok(order)
    })();
    record_status(store, &stmt);
    store.record_trial_access(TrialReadAccess::FreeSegmentMemberships {
        segment,
        rows: count,
    });
    result
}

fn audit_free_inventory(
    store: &SqliteHeapStore,
    slot_count: u32,
    free_len: u32,
) -> Result<(), StoreError> {
    let segments = free_seg_count(free_len);
    let (packed, membership): (u64, u64) = store
        .conn
        .query_row(
            "SELECT (SELECT COUNT(*) FROM free_segs),
                    (SELECT COUNT(*) FROM trial_free_slot)",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .map_err(sql_err)?;
    if packed != u64::from(segments) || membership != u64::from(free_len) {
        return Err(bad_row());
    }
    for segment in 0..segments {
        read_free_segment_with_projection(
            store,
            segment,
            free_seg_len(free_len, segment),
            slot_count,
        )?;
    }
    Ok(())
}

impl SqliteHeapStore {
    /// Exhaustively check the packed allocator order and the SQLite
    /// membership projection against the current manifest, including any
    /// rows outside its geometry. This audit does not qualify the history
    /// for selective restore and is separate from normal publication.
    pub fn audit_free_inventory(&self) -> Result<(), StoreError> {
        self.require_trial_maps()?;
        let manifest = self.manifest()?;
        audit_free_inventory(self, manifest.slot_count, manifest.free_len)
    }
}

fn put_free_segment(
    put: &mut rusqlite::Statement<'_>,
    seg: u32,
    bytes: &[u8],
    slot_count: u32,
) -> Result<usize, StoreError> {
    let entries = bytes.chunks_exact(4);
    if !entries.remainder().is_empty() {
        return Err(bad_row());
    }
    let mut inserted = 0;
    for entry in entries {
        let slot = u32::from_be_bytes(entry.try_into().map_err(|_| bad_row())?);
        if slot == 0 || slot >= slot_count {
            return Err(bad_row());
        }
        inserted += put.execute(params![slot, seg]).map_err(sql_err)?;
    }
    Ok(inserted)
}

pub(crate) fn record_write_attempt(
    counts: &std::cell::Cell<TrialReadCounts>,
    updates: &[TrialMapUpdate],
    retired: &[u32],
) {
    let mut measured = counts.get();
    measured.header_update_attempts += updates.len() as u64;
    measured.entry_update_attempts += updates
        .iter()
        .map(|update| update.rows.len() as u64)
        .sum::<u64>();
    measured.owner_retire_attempts += retired.len() as u64;
    counts.set(measured);
}

fn bad_row() -> StoreError {
    StoreError::Snapshot(ironhorse_snapshot::SnapshotError::Corrupt(
        "sqlite: invalid native Map row",
    ))
}

fn decoded_row(
    store: &SqliteHeapStore,
    header: TrialMapHeader,
    row: &rusqlite::Row<'_>,
) -> Result<TrialMapRow, StoreError> {
    let ordinal = row.get(0).map_err(sql_err)?;
    let canonical = blob(row, 1)?;
    let key = blob(row, 2)?;
    let value = blob(row, 3)?;
    store.record_trial_access(TrialReadAccess::MapRow {
        owner: header.owner,
        ordinal,
        bytes: 4 + canonical.len() + key.len() + value.len(),
    });
    if ordinal >= header.count || key.len() != SLOT_RECORD_BYTES || value.len() != SLOT_RECORD_BYTES
    {
        return Err(bad_row());
    }
    let key = decode_slot(key).map_err(|_| bad_row())?;
    let value = decode_slot(value).map_err(|_| bad_row())?;
    let fixed_key: TrialMapKey = canonical.try_into().map_err(|_| bad_row())?;
    if trial_map_key(key) != Some(fixed_key) || !trial_map_value_allowed(value) {
        return Err(bad_row());
    }
    for slot in [key, value] {
        if !slot.next.is_null() {
            return Err(bad_row());
        }
        if let Payload::Reference(index) = slot.value {
            if !check_reference_kind(
                &store.conn,
                store.trial_slot_count.get(),
                index.0,
                Some(store.trial_diagnostics()),
            )? {
                return Err(bad_row());
            }
        }
    }
    Ok(TrialMapRow {
        ordinal,
        key,
        value,
    })
}

pub(crate) fn blob<'a>(row: &'a rusqlite::Row<'_>, column: usize) -> Result<&'a [u8], StoreError> {
    row.get_ref(column)
        .map_err(sql_err)?
        .as_blob()
        .map_err(|_| bad_row())
}

pub(crate) fn check_reference_kind(
    conn: &Connection,
    slot_count: u32,
    index: u32,
    diagnostics: Option<TrialDiagnostics<'_>>,
) -> Result<bool, StoreError> {
    if let Some(diagnostics) = diagnostics {
        let mut measured = diagnostics.counts.get();
        measured.slot_kind_reads += 1;
        diagnostics.counts.set(measured);
    }
    // The root global is a valid identity at slot zero. SlotIndex::NULL
    // is u32::MAX and the ordinary geometry check already rejects it.
    if index >= slot_count {
        return Ok(false);
    }
    let mut statement = conn
        .prepare_cached(
            "SELECT kind, EXISTS(SELECT 1 FROM trial_free_slot f WHERE f.slot = s.slot)
             FROM trial_slot_record s WHERE s.slot = ?1",
        )
        .map_err(sql_err)?;
    let kind: Result<Option<(u8, bool)>, _> = statement
        .query_row(params![index], |row| Ok((row.get(0)?, row.get(1)?)))
        .optional();
    if let Some(diagnostics) = diagnostics {
        diagnostics.record_status(&statement);
    } else {
        statement.reset_status(StatementStatus::VmStep);
        statement.reset_status(StatementStatus::FullscanStep);
    }
    let (kind, free) = kind
        .map_err(sql_err)?
        .ok_or(StoreError::MissingRow("trial map reference", index))?;
    if let Some(diagnostics) = diagnostics {
        diagnostics.record_access(TrialReadAccess::SlotKind { index });
    }
    Ok(!free && kind == Kind::Instance as u8)
}

pub(crate) fn read_row(
    store: &SqliteHeapStore,
    owner: u32,
    key: Option<TrialMapKey>,
    ordinal: u32,
) -> Result<Option<TrialMapRow>, StoreError> {
    let header = read_header(store, owner)?;
    let (sql, address): (_, &dyn rusqlite::ToSql) = match &key {
        Some(key) => (
            "SELECT ordinal, key, key_slot, value_slot
             FROM trial_map_row INDEXED BY trial_map_by_key WHERE owner = ?1 AND key = ?2",
            key,
        ),
        None => (
            "SELECT ordinal, key, key_slot, value_slot
             FROM trial_map_row WHERE owner = ?1 AND ordinal = ?2",
            &ordinal,
        ),
    };
    let mut statement = store.conn.prepare_cached(sql).map_err(sql_err)?;
    let result = (|| {
        let mut rows = statement.query(params![owner, address]).map_err(sql_err)?;
        let raw = rows.next().map_err(sql_err)?;
        let mut measured = store.trial_counts.get();
        measured.rows += u64::from(raw.is_some());
        store.trial_counts.set(measured);
        raw.map(|row| decoded_row(store, header, row)).transpose()
    })();
    let mut measured = store.trial_counts.get();
    measured.key_reads += u64::from(key.is_some());
    measured.order_reads += u64::from(key.is_none());
    store.trial_counts.set(measured);
    record_status(store, &statement);
    result
}

pub(crate) fn order_block(
    store: &SqliteHeapStore,
    owner: u32,
    first: u32,
    count: u32,
) -> Result<Vec<TrialMapRow>, StoreError> {
    let header = read_header(store, owner)?;
    let expected = count.min(header.count.saturating_sub(first));
    let reaches_end = count > 0 && first + expected >= header.count;
    let limit = u64::from(expected) + u64::from(reaches_end);
    let mut statement = store
        .conn
        .prepare_cached(
            "SELECT ordinal, key, key_slot, value_slot FROM trial_map_row
         WHERE owner = ?1 AND ordinal >= ?2 ORDER BY ordinal LIMIT ?3",
        )
        .map_err(sql_err)?;
    let result = (|| {
        let mut output = Vec::new();
        let mut rows = statement
            .query(params![owner, first, limit])
            .map_err(sql_err)?;
        for ordinal in first..first + expected {
            let row = rows
                .next()
                .map_err(sql_err)?
                .ok_or(StoreError::MissingRow("trial map order", ordinal))?;
            let mut measured = store.trial_counts.get();
            measured.rows += 1;
            store.trial_counts.set(measured);
            let row = decoded_row(store, header, row)?;
            if row.ordinal != ordinal {
                return Err(StoreError::MissingRow("trial map order", ordinal));
            }
            output.push(row);
        }
        if reaches_end {
            if let Some(row) = rows.next().map_err(sql_err)? {
                decoded_row(store, header, row)?;
                return Err(bad_row());
            }
        }
        Ok(output)
    })();
    let mut measured = store.trial_counts.get();
    measured.order_reads += 1;
    store.trial_counts.set(measured);
    record_status(store, &statement);
    result
}

pub(crate) fn visit_order(
    store: &SqliteHeapStore,
    owner: u32,
    visit: &mut dyn FnMut(TrialMapRow),
) -> Result<(), StoreError> {
    let header = read_header(store, owner)?;
    let mut statement = store.conn.prepare_cached(
        "SELECT ordinal, key, key_slot, value_slot FROM trial_map_row WHERE owner = ?1 ORDER BY ordinal",
    ).map_err(sql_err)?;
    let result = (|| {
        let mut rows = statement.query(params![owner]).map_err(sql_err)?;
        for ordinal in 0..header.count {
            let row = rows
                .next()
                .map_err(sql_err)?
                .ok_or(StoreError::MissingRow("trial map order", ordinal))?;
            let mut measured = store.trial_counts.get();
            measured.trace_rows += 1;
            store.trial_counts.set(measured);
            let row = decoded_row(store, header, row)?;
            if row.ordinal != ordinal {
                return Err(StoreError::MissingRow("trial map order", ordinal));
            }
            visit(row);
        }
        if let Some(row) = rows.next().map_err(sql_err)? {
            // Record the extra row, then reject its ordinal before tracing it.
            decoded_row(store, header, row)?;
            return Err(bad_row());
        }
        Ok(())
    })();
    record_status(store, &statement);
    result
}

pub(crate) fn retire(conn: &Connection, owners: &[u32]) -> Result<(), StoreError> {
    if owners.is_empty() {
        return Ok(());
    }
    let mut rows = conn
        .prepare_cached("DELETE FROM trial_map_row WHERE owner = ?1")
        .map_err(sql_err)?;
    let mut header = conn
        .prepare_cached("DELETE FROM trial_map_header WHERE owner = ?1")
        .map_err(sql_err)?;
    for owner in owners {
        rows.execute(params![owner]).map_err(sql_err)?;
        if header.execute(params![owner]).map_err(sql_err)? != 1 {
            return Err(bad_row());
        }
    }
    Ok(())
}

pub(crate) fn update(conn: &Connection, batch: &[TrialMapUpdate]) -> Result<(), StoreError> {
    if batch.is_empty() {
        return Ok(());
    }
    let mut header_write = conn
        .prepare_cached(
            "UPDATE trial_map_header SET entry_count = ?2, table_length = ?3 WHERE owner = ?1",
        )
        .map_err(sql_err)?;
    let mut submit = conn
        .prepare_cached(
            "INSERT INTO trial_map_row (owner, ordinal, key, key_slot, value_slot)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(owner, ordinal) DO UPDATE SET value_slot = excluded.value_slot
         WHERE key = excluded.key",
        )
        .map_err(sql_err)?;
    let mut key_slot = Vec::with_capacity(SLOT_RECORD_BYTES);
    let mut value_slot = Vec::with_capacity(SLOT_RECORD_BYTES);
    for update in batch {
        let header = update.header;
        if header_write
            .execute(params![header.owner, header.count, header.table_length])
            .map_err(sql_err)?
            != 1
        {
            return Err(bad_row());
        }
        for row in &update.rows {
            if row.ordinal >= header.count
                || !row.key.next.is_null()
                || !row.value.next.is_null()
                || !trial_map_value_allowed(row.value)
            {
                return Err(bad_row());
            }
            let key = trial_map_key(row.key).ok_or_else(bad_row)?;
            key_slot.clear();
            value_slot.clear();
            encode_slot(&row.key, &mut key_slot);
            encode_slot(&row.value, &mut value_slot);
            if submit
                .execute(params![
                    header.owner,
                    row.ordinal,
                    key,
                    key_slot,
                    value_slot
                ])
                .map_err(sql_err)?
                != 1
            {
                return Err(bad_row());
            }
        }
    }
    Ok(())
}

impl SqliteHeapStore {
    pub fn arm_trial_commit_failure(&self) -> Result<(), StoreError> {
        self.require_trial_maps()?;
        self.conn
            .execute_batch(
                "CREATE TEMP TRIGGER fail_trial_manifest BEFORE UPDATE OF value ON meta
             WHEN new.key = 'manifest'
             BEGIN SELECT RAISE(ABORT, 'trial forced failure before commit'); END",
            )
            .map_err(sql_err)
    }

    pub fn disarm_trial_commit_failure(&self) -> Result<(), StoreError> {
        self.require_trial_maps()?;
        self.conn
            .execute_batch("DROP TRIGGER fail_trial_manifest")
            .map_err(sql_err)
    }

    pub fn trial_read_counts(&self) -> TrialReadCounts {
        self.trial_counts.get()
    }

    pub(crate) fn require_trial_maps(&self) -> Result<(), StoreError> {
        if !self.trial_maps {
            return Err(StoreError::Unsupported(
                "operation requires a native Map fixture",
            ));
        }
        Ok(())
    }

    /// Enable per-row attribution for this run. Each transferred row,
    /// including repeated reads, appends an event until the trace is taken.
    pub fn start_trial_read_trace(&self) {
        self.trial_accesses.replace(Some(Vec::new()));
    }

    pub fn take_trial_read_trace(&self) -> Vec<TrialReadAccess> {
        self.trial_accesses.take().unwrap_or_default()
    }

    pub(crate) fn record_trial_access(&self, access: TrialReadAccess) {
        self.trial_diagnostics().record_access(access);
    }

    pub(crate) fn trial_diagnostics(&self) -> TrialDiagnostics<'_> {
        TrialDiagnostics {
            counts: &self.trial_counts,
            accesses: &self.trial_accesses,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct TrialDiagnostics<'a> {
    pub(crate) counts: &'a Cell<TrialReadCounts>,
    pub(crate) accesses: &'a RefCell<Option<Vec<TrialReadAccess>>>,
}

impl TrialDiagnostics<'_> {
    fn record_slot_query(self, statement: &rusqlite::Statement<'_>) {
        let mut measured = self.counts.get();
        measured.slot_record_queries += 1;
        measured.slot_record_vm_steps += statement.get_status(StatementStatus::VmStep) as u64;
        self.counts.set(measured);
        self.record_status(statement);
    }

    fn record_slot_patch(self, index: u32, bytes: usize) {
        let mut measured = self.counts.get();
        measured.slot_patch_records += 1;
        self.counts.set(measured);
        self.record_access(TrialReadAccess::SlotRecord { index, bytes });
    }

    fn record_status(self, statement: &rusqlite::Statement<'_>) {
        let mut measured = self.counts.get();
        measured.vm_steps += statement.reset_status(StatementStatus::VmStep) as u64;
        measured.full_scan_steps += statement.reset_status(StatementStatus::FullscanStep) as u64;
        self.counts.set(measured);
    }

    pub(crate) fn record_access(self, access: TrialReadAccess) {
        let mut measured = self.counts.get();
        measured.logical_bytes += match access {
            TrialReadAccess::Header { bytes, .. } => {
                measured.header_rows += 1;
                bytes as u64
            }
            TrialReadAccess::SlotRecord { bytes, .. } => {
                measured.slot_records += 1;
                bytes as u64
            }
            TrialReadAccess::SlotPage { bytes, .. } => {
                measured.slot_pages += 1;
                bytes as u64
            }
            TrialReadAccess::ChunkExtent { bytes, .. } => {
                measured.chunk_extents += 1;
                bytes as u64
            }
            TrialReadAccess::FreeSegment { bytes, .. } => {
                measured.free_segments_read += 1;
                measured.free_segment_bytes_read += bytes as u64;
                bytes as u64
            }
            TrialReadAccess::FreeMembership { .. } => {
                measured.free_membership_probes += 1;
                1
            }
            TrialReadAccess::FreeSegmentMemberships { rows, .. } => {
                measured.free_segment_memberships_read += rows as u64;
                4 * rows as u64
            }
            TrialReadAccess::SmallSection { bytes, .. }
            | TrialReadAccess::MapRow { bytes, .. }
            | TrialReadAccess::MutableRow { bytes, .. } => bytes as u64,
            TrialReadAccess::MutableOrder { bytes, .. } => {
                measured.mutable_order_projections += 1;
                bytes as u64
            }
            TrialReadAccess::SlotProjections { rows, bytes, .. } => {
                measured.slot_projection_rows += rows as u64;
                bytes as u64
            }
            TrialReadAccess::SlotPageLength { .. } => 0,
            TrialReadAccess::SlotKind { .. } => {
                measured.slot_kind_projections += 1;
                2
            }
        };
        self.counts.set(measured);
        if let Some(events) = self.accesses.borrow_mut().as_mut() {
            events.push(access);
        }
    }
}

impl SqliteHeapStore {
    /// One-time conversion of a closed ordinary v38 fixture on a
    /// disposable copy. Reopen it with `open_trial_maps` after conversion.
    pub fn convert_trial_maps(&mut self, expected: &Signature) -> Result<usize, StoreError> {
        if self.trial_maps || self.publication_profile.is_some() {
            return Err(StoreError::Unsupported(
                "conversion requires an ordinary v38 fixture",
            ));
        }
        let mut manifest = self.manifest()?;
        if manifest.store_schema != TRIAL_FIXTURE_SCHEMA {
            return Err(StoreError::Unsupported(
                "conversion requires an ordinary v38 fixture",
            ));
        }
        validate_store_content(self, expected)?;
        if !super::edge_pairs_current(&self.conn, manifest.epoch)? {
            return Err(StoreError::Unsupported("fixture edge index is stale"));
        }
        let mut state = SmallState::decode(&self.read_small_state()?)?;
        // Collection cursor rows can outlive their iterable. Without a
        // live kind witness, either Map or Set history could have produced
        // them, so reject the entire historical collection-cursor family.
        if state
            .iterators
            .iter()
            .any(|row| (5..=7).contains(&row.kind))
        {
            return Err(StoreError::Unsupported(
                "historical collection cursor in native Map fixture",
            ));
        }
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(sql_err)?;
        if Self::stored_manifest(&tx)?.as_ref() != Some(&manifest) {
            return Err(StoreError::Unsupported(
                "trial map conversion requires sole ownership",
            ));
        }
        create_layout(&tx)?;
        let count = seed_maps(&tx, &mut state)?;
        {
            let mut get = tx
                .prepare("SELECT page, bytes FROM slot_pages ORDER BY page")
                .map_err(sql_err)?;
            let mut put = tx
                .prepare("INSERT INTO trial_slot_record (slot, kind, bytes, page_targets) VALUES (?1, ?2, ?3, ?4)")
                .map_err(sql_err)?;
            let mut rows = get.query([]).map_err(sql_err)?;
            while let Some(row) = rows.next().map_err(sql_err)? {
                let page = row.get(0).map_err(sql_err)?;
                let bytes = row
                    .get_ref(1)
                    .map_err(sql_err)?
                    .as_blob()
                    .map_err(|_| bad_row())?;
                put_slot_page(&mut put, page, bytes)?;
            }
        }
        {
            let mut get = tx
                .prepare("SELECT seg, bytes FROM free_segs ORDER BY seg")
                .map_err(sql_err)?;
            let mut put = tx
                .prepare("INSERT INTO trial_free_slot (slot, seg) VALUES (?1, ?2)")
                .map_err(sql_err)?;
            let mut rows = get.query([]).map_err(sql_err)?;
            while let Some(row) = rows.next().map_err(sql_err)? {
                let seg = row.get(0).map_err(sql_err)?;
                put_free_segment(&mut put, seg, blob(row, 1)?, manifest.slot_count)?;
            }
        }
        let section = SmallSection::Collections;
        let bytes = state.encode_section(section);
        let hash = section_hash(section, &bytes);
        tx.execute(
            "UPDATE small_sections SET bytes = ?2, hash = ?3 WHERE id = ?1",
            params![section.id(), bytes, &hash[..]],
        )
        .map_err(sql_err)?;
        manifest.signature = trial_signature();
        manifest.token = RandomTokens.next_token()?;
        tx.execute(
            "UPDATE meta SET value = ?2 WHERE key = ?1",
            params![META_MANIFEST, manifest.encode()],
        )
        .map_err(sql_err)?;
        tx.pragma_update(None, "application_id", Self::TRIAL_MAP_ID)
            .map_err(sql_err)?;
        tx.commit().map_err(sql_err)?;
        self.trial_maps = true;
        self.trial_slot_count.set(manifest.slot_count);
        Ok(count)
    }
}

#[cfg(test)]
#[path = "../tests/fixtures/free_membership.rs"]
mod free_membership_tests;
