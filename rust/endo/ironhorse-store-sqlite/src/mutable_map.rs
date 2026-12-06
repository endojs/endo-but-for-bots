//! Generation-qualified Map rows for the exclusive mutable publication profiles.

use ironhorse_snapshot::store::{HeapStore, MutableMapSeed};
use ironhorse_snapshot::{decode_slot, encode_slot, SnapshotError, StoreError, StoreManifest};
use ironhorse_vm::trial_map::successor::{
    primitive_value_allowed, reference_key, reference_value_allowed, Base, Delta, Header,
    Inventory, Order, Row, Scope,
};
use ironhorse_vm::trial_map::{trial_map_key, TrialMapKey};
use ironhorse_vm::value::canonicalize_nan;
use ironhorse_vm::{Payload, Slot};
use rusqlite::{params, Connection, OptionalExtension};

use super::trial_map::{
    blob, check_index_definition, check_reference_kind, record_status, TrialDiagnostics,
    TrialReadAccess,
};
use super::{sql_err, SqliteHeapStore};

const KEY_INDEX: &str =
    "CREATE UNIQUE INDEX mutable_map_by_key ON mutable_map_row (namespace, generation, key)";
const TERMINAL: u64 = i64::MAX as u64;
const LIVE_LIMIT: u32 = 1_004_096;
const HISTORY_LIMIT: u64 = 4_194_304;
const ROW_BYTES: usize = 65;
const ORDER_BYTES: usize = 24;
const HEADER_BYTES: usize = 32;
const ROW_ACTION_LIMIT: usize = 2_048;
const DELTA_BYTES_LIMIT: usize = 96 * 1024;
const INITIAL_NAMESPACE: u64 = 1;
const HEADER_TABLE: &str = "CREATE TABLE mutable_map_header (
           owner INTEGER PRIMARY KEY CHECK (owner > 0), namespace INTEGER NOT NULL UNIQUE CHECK (namespace > 0),
           generation INTEGER NOT NULL CHECK (generation >= 0),
           entry_count INTEGER NOT NULL CHECK (entry_count >= 0),
           next_ordinal INTEGER NOT NULL CHECK (next_ordinal >= entry_count)
         )";
const ROW_TABLE: &str = "CREATE TABLE mutable_map_row (
           namespace INTEGER NOT NULL CHECK (namespace > 0), generation INTEGER NOT NULL CHECK (generation >= 0),
           ordinal INTEGER NOT NULL CHECK (ordinal >= 0),
           key BLOB NOT NULL CHECK (length(key) = 9),
           key_slot BLOB NOT NULL CHECK (length(key_slot) = 20),
           value_slot BLOB NOT NULL CHECK (length(value_slot) = 20),
           PRIMARY KEY (namespace, generation, ordinal)
         ) WITHOUT ROWID";
const CONTROL_TABLE: &str = "CREATE TABLE mutable_map_control (
           id INTEGER PRIMARY KEY CHECK (id = 1),
           owner INTEGER NOT NULL CHECK (owner > 0),
           namespace_watermark INTEGER NOT NULL CHECK (namespace_watermark > 0),
           retained_rows INTEGER NOT NULL CHECK (retained_rows >= 0),
           retained_bytes INTEGER NOT NULL CHECK (retained_bytes >= 0)
         )";
// The watermark and retained inventory survive the lifetime of the live owner.
const COLLECTION_CONTROL_TABLE: &str = "CREATE TABLE mutable_map_control (
           id INTEGER PRIMARY KEY CHECK (id = 1),
           owner INTEGER CHECK (owner > 0),
           namespace_watermark INTEGER NOT NULL CHECK (namespace_watermark > 0),
           retained_rows INTEGER NOT NULL CHECK (retained_rows >= 0),
           retained_bytes INTEGER NOT NULL CHECK (retained_bytes >= 0)
         )";

fn control_table(collection: bool) -> &'static str {
    if collection {
        COLLECTION_CONTROL_TABLE
    } else {
        CONTROL_TABLE
    }
}

fn corrupt() -> StoreError {
    StoreError::Snapshot(SnapshotError::Corrupt(
        "sqlite: invalid mutable Map row or header",
    ))
}

pub(crate) fn has_layout(conn: &Connection) -> Result<bool, StoreError> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name IN
         ('mutable_map_control', 'mutable_map_header', 'mutable_map_row', 'mutable_map_by_key'))",
        [],
        |row| row.get(0),
    )
    .map_err(sql_err)
}

pub(crate) fn create_layout(conn: &Connection, collection: bool) -> Result<(), StoreError> {
    conn.execute_batch(&format!(
        "{HEADER_TABLE}; {ROW_TABLE}; {}; {KEY_INDEX};",
        control_table(collection)
    ))
    .map_err(sql_err)
}

pub(crate) fn check_format(
    conn: &Connection,
    manifest: &StoreManifest,
    collection: bool,
) -> Result<(), StoreError> {
    for (name, sql) in [
        ("mutable_map_header", HEADER_TABLE),
        ("mutable_map_row", ROW_TABLE),
        ("mutable_map_control", control_table(collection)),
    ] {
        let matches: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type = 'table' AND name = ?1 AND sql = ?2)",
            params![name, sql],
            |row| row.get(0),
        ).map_err(sql_err)?;
        if !matches {
            return Err(StoreError::Unsupported("incompatible mutable Map table"));
        }
    }
    let historical: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name IN ('trial_map_header', 'trial_map_row', 'trial_map_by_key'))",
        [],
        |row| row.get(0),
    ).map_err(sql_err)?;
    if historical || !super::publication::exists(conn)? {
        return Err(StoreError::Unsupported("mixed mutable Map layout"));
    }
    check_index_definition(conn, "mutable_map_by_key", KEY_INDEX)?;
    super::trial_map::check_projection_layout(conn, manifest, true)?;
    read_directory(conn, manifest.slot_count, None, collection)?;
    Ok(())
}

fn raw_header(row: &rusqlite::Row<'_>) -> rusqlite::Result<Header> {
    Ok(Header {
        owner: row.get(0)?,
        scope: Scope {
            namespace: row.get(1)?,
            generation: row.get(2)?,
        },
        count: row.get(3)?,
        next_ordinal: row.get(4)?,
    })
}

fn valid_header(header: Header, slots: u32) -> bool {
    header.owner > 0
        && header.owner < slots
        && (1..=TERMINAL).contains(&header.scope.namespace)
        && header.scope.generation <= TERMINAL
        && header.count <= LIVE_LIMIT
        && (u64::from(header.count)..=TERMINAL).contains(&header.next_ordinal)
}

fn read_control(conn: &Connection) -> Result<(Option<u32>, u64, Inventory), StoreError> {
    let (owner, watermark, rows, bytes): (Option<u32>, u64, u64, u64) = conn.query_row(
        "SELECT owner, namespace_watermark, retained_rows, retained_bytes FROM mutable_map_control WHERE id = 1",
        [],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
    ).optional().map_err(sql_err)?.ok_or_else(corrupt)?;
    // These profiles allocate a single namespace at bootstrap.
    if watermark != INITIAL_NAMESPACE || rows > HISTORY_LIMIT || bytes != rows * ROW_BYTES as u64 {
        return Err(corrupt());
    }
    Ok((owner, watermark, Inventory { rows, bytes }))
}

fn read_directory(
    conn: &Connection,
    slots: u32,
    store: Option<&SqliteHeapStore>,
    collection: bool,
) -> Result<(Option<Header>, Inventory), StoreError> {
    let (owner, watermark, inventory) = read_control(conn)?;
    let mut stmt = conn.prepare_cached(
        "SELECT owner, namespace, generation, entry_count, next_ordinal FROM mutable_map_header ORDER BY owner LIMIT 2",
    ).map_err(sql_err)?;
    let result = (|| {
        let mut rows = stmt.query([]).map_err(sql_err)?;
        let Some(row) = rows.next().map_err(sql_err)? else {
            if collection && owner.is_none() {
                return Ok((None, inventory));
            }
            return Err(corrupt());
        };
        let header = raw_header(row).map_err(sql_err)?;
        if let Some(store) = store {
            observe_header(store, header);
        }
        if rows.next().map_err(sql_err)?.is_some()
            || !valid_header(header, slots)
            || Some(header.owner) != owner
            || header.scope.namespace != watermark
            || u64::from(header.count) > inventory.rows
        {
            return Err(corrupt());
        }
        Ok((Some(header), inventory))
    })();
    if let Some(store) = store {
        record_status(store, &stmt);
    }
    result
}

pub(crate) fn directory(store: &SqliteHeapStore) -> Result<(Vec<Header>, Inventory), StoreError> {
    let (header, inventory) = read_directory(
        &store.conn,
        store.trial_slot_count.get(),
        Some(store),
        store.supports_collection_publication(),
    )?;
    Ok((header.into_iter().collect(), inventory))
}

fn observe_header(store: &SqliteHeapStore, header: Header) {
    store.record_trial_access(TrialReadAccess::Header {
        owner: header.owner,
        bytes: HEADER_BYTES,
    });
}

fn read_header(
    conn: &Connection,
    owner: u32,
    store: Option<&SqliteHeapStore>,
) -> Result<Header, StoreError> {
    let mut stmt = conn.prepare_cached(
        "SELECT owner, namespace, generation, entry_count, next_ordinal FROM mutable_map_header WHERE owner = ?1",
    ).map_err(sql_err)?;
    let result = stmt
        .query_row([owner], raw_header)
        .optional()
        .map_err(sql_err);
    if let Some(store) = store {
        record_status(store, &stmt);
    }
    let header = result?.ok_or(StoreError::MissingRow("mutable Map header", owner))?;
    if let Some(store) = store {
        observe_header(store, header);
    }
    Ok(header)
}

fn check_base(store: &SqliteHeapStore, base: Base) -> Result<(), StoreError> {
    if base.epoch != store.mutable_epoch.get()
        || !valid_header(base.header, store.trial_slot_count.get())
        || read_header(&store.conn, base.header.owner, Some(store))? != base.header
    {
        return Err(StoreError::Unsupported("stale mutable Map base"));
    }
    Ok(())
}

fn check_order(header: Header, order: Order) -> Result<Order, StoreError> {
    if header.count == 0 || order.scope != header.scope || order.ordinal >= header.next_ordinal {
        return Err(corrupt());
    }
    Ok(order)
}

fn raw_order(row: &rusqlite::Row<'_>) -> Result<Order, StoreError> {
    Ok(Order {
        scope: Scope {
            namespace: row.get(0).map_err(sql_err)?,
            generation: row.get(1).map_err(sql_err)?,
        },
        ordinal: row.get(2).map_err(sql_err)?,
    })
}

fn slot_bytes(slot: Slot) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(20);
    encode_slot(&slot, &mut bytes);
    bytes
}

fn clean_slot(slot: Slot) -> bool {
    slot.next.is_null()
        && slot.id == 0
        && slot.flag == 0
        && !matches!(slot.value, Payload::Number(n) if n.to_bits() != canonicalize_nan(n).to_bits())
}

fn key_allowed(key: TrialMapKey, reference: bool) -> bool {
    match key[0] {
        0 if reference => {
            let n = f64::from_be_bytes(key[1..].try_into().expect("eight key payload bytes"));
            reference_key(Slot::number(n)) == Some(key)
        }
        0 => true,
        1 if reference => key[1..5] == [0; 4] && key[5..] != [0xff; 4],
        _ => false,
    }
}

fn check_row(header: Header, row: Row, reference: bool) -> Result<(), StoreError> {
    check_order(header, row.order)?;
    let (canonical_key, value_allowed) = if reference {
        (reference_key(row.key), reference_value_allowed(row.value))
    } else {
        (trial_map_key(row.key), primitive_value_allowed(row.value))
    };
    if !clean_slot(row.key)
        || !clean_slot(row.value)
        || !key_allowed(row.canonical_key, reference)
        || canonical_key != Some(row.canonical_key)
        || matches!(row.key.value, Payload::Number(n) if n.to_bits() == (-0.0_f64).to_bits())
        || !value_allowed
    {
        return Err(corrupt());
    }
    Ok(())
}

fn check_row_references(
    conn: &Connection,
    slots: u32,
    row: Row,
    diagnostics: Option<TrialDiagnostics<'_>>,
    candidate: bool,
) -> Result<(), StoreError> {
    for slot in [row.key, row.value] {
        if let Payload::Reference(index) = slot.value {
            if !check_reference_kind(conn, slots, index.0, diagnostics)? {
                let error = StoreError::Snapshot(SnapshotError::Corrupt(
                    "sqlite: invalid mutable Map reference locator",
                ));
                // A candidate can name a non-instance in an otherwise sound
                // heap. Preserve lookup errors such as a missing SQL row.
                return Err(if candidate {
                    StoreError::BatchRejected(Box::new(error))
                } else {
                    error
                });
            }
        }
    }
    Ok(())
}

fn decode_entry(bytes: &[u8]) -> Result<Slot, StoreError> {
    if bytes.len() != 20 {
        return Err(corrupt());
    }
    let slot = decode_slot(bytes).map_err(|_| corrupt())?;
    if slot_bytes(slot) != bytes {
        return Err(corrupt());
    }
    Ok(slot)
}

fn decode_row(
    raw: &rusqlite::Row<'_>,
    order: Order,
    header: Header,
    reference: bool,
) -> Result<Row, StoreError> {
    let row = Row {
        order,
        canonical_key: blob(raw, 3)?.try_into().map_err(|_| corrupt())?,
        key: decode_entry(blob(raw, 4)?)?,
        value: decode_entry(blob(raw, 5)?)?,
    };
    check_row(header, row, reference)?;
    Ok(row)
}

const KEY_QUERY: &str = "SELECT namespace, generation, ordinal, key, key_slot, value_slot
    FROM mutable_map_row INDEXED BY mutable_map_by_key
    WHERE namespace = ?1 AND generation = ?2 AND key = ?3";
const RANGE_QUERY: &str = "SELECT namespace, generation, ordinal, key, key_slot, value_slot
    FROM mutable_map_row WHERE namespace = ?1 AND generation = ?2 AND ordinal >= ?3
    ORDER BY ordinal LIMIT 1";
const PREDECESSOR_QUERY: &str = "SELECT namespace, generation, ordinal FROM mutable_map_row
    WHERE namespace = ?1 AND generation = ?2 AND ordinal < ?3 ORDER BY ordinal DESC LIMIT 1";
const SUCCESSOR_QUERY: &str = "SELECT namespace, generation, ordinal FROM mutable_map_row
    WHERE namespace = ?1 AND generation = ?2 AND ordinal > ?3 ORDER BY ordinal LIMIT 1";

pub(crate) fn select(
    store: &SqliteHeapStore,
    base: Base,
    key: Option<TrialMapKey>,
    q: u64,
) -> Result<Option<Row>, StoreError> {
    check_base(store, base)?;
    let reference = store.supports_reference_publication();
    if q > TERMINAL || key.is_some_and(|key| !key_allowed(key, reference)) {
        return Err(corrupt());
    }
    let (sql, bound): (_, &dyn rusqlite::ToSql) = match &key {
        Some(key) => (KEY_QUERY, key),
        None => (RANGE_QUERY, &q),
    };
    let mut stmt = store.conn.prepare_cached(sql).map_err(sql_err)?;
    let result = (|| {
        let scope = base.header.scope;
        let mut rows = stmt
            .query(params![scope.namespace, scope.generation, bound])
            .map_err(sql_err)?;
        let Some(raw) = rows.next().map_err(sql_err)? else {
            return Ok(None);
        };
        let mut counts = store.trial_counts.get();
        counts.rows += 1;
        store.trial_counts.set(counts);
        let order = raw_order(raw)?;
        store.record_trial_access(TrialReadAccess::MutableRow {
            owner: base.header.owner,
            ordinal: order.ordinal,
            bytes: ORDER_BYTES + blob(raw, 3)?.len() + blob(raw, 4)?.len() + blob(raw, 5)?.len(),
        });
        let row = decode_row(raw, order, base.header, reference)?;
        if key.is_some_and(|key| key != row.canonical_key) || row.order.ordinal < q {
            return Err(corrupt());
        }
        if reference {
            check_row_references(
                &store.conn,
                store.trial_slot_count.get(),
                row,
                Some(store.trial_diagnostics()),
                false,
            )?;
        }
        Ok(Some(row))
    })();
    let mut counts = store.trial_counts.get();
    counts.key_reads += u64::from(key.is_some());
    counts.order_reads += u64::from(key.is_none());
    store.trial_counts.set(counts);
    record_status(store, &stmt);
    result
}

pub(crate) fn neighbor(
    store: &SqliteHeapStore,
    base: Base,
    ordinal: u64,
    predecessor: bool,
) -> Result<Option<Order>, StoreError> {
    check_base(store, base)?;
    if ordinal > TERMINAL {
        return Err(corrupt());
    }
    let scope = base.header.scope;
    let query = if predecessor {
        PREDECESSOR_QUERY
    } else {
        SUCCESSOR_QUERY
    };
    let mut stmt = store.conn.prepare_cached(query).map_err(sql_err)?;
    let result = (|| {
        let mut rows = stmt
            .query(params![scope.namespace, scope.generation, ordinal])
            .map_err(sql_err)?;
        let Some(raw) = rows.next().map_err(sql_err)? else {
            return Ok(None);
        };
        let order = raw_order(raw)?;
        store.record_trial_access(TrialReadAccess::MutableOrder {
            owner: base.header.owner,
            ordinal: order.ordinal,
            bytes: ORDER_BYTES,
        });
        if (predecessor && order.ordinal >= ordinal) || (!predecessor && order.ordinal <= ordinal) {
            return Err(corrupt());
        }
        Ok(Some(check_order(base.header, order)?))
    })();
    let mut counts = store.trial_counts.get();
    counts.order_reads += 1;
    store.trial_counts.set(counts);
    record_status(store, &stmt);
    result
}

fn insert_row(put: &mut rusqlite::Statement<'_>, row: Row) -> Result<(), StoreError> {
    put.execute(params![
        row.order.scope.namespace,
        row.order.scope.generation,
        row.order.ordinal,
        row.canonical_key,
        slot_bytes(row.key),
        slot_bytes(row.value),
    ])
    .map_err(sql_err)?;
    Ok(())
}

const INSERT_ROW: &str = "INSERT INTO mutable_map_row
    (namespace, generation, ordinal, key, key_slot, value_slot) VALUES (?1, ?2, ?3, ?4, ?5, ?6)";

pub(crate) fn seed(
    conn: &Connection,
    seed: &MutableMapSeed,
    slots: u32,
    reference: bool,
) -> Result<(), StoreError> {
    let h = seed.header;
    if !valid_header(h, slots)
        || h.scope.namespace != 1
        || h.scope.generation != 0
        || h.count == 0
        || h.count as usize != seed.rows.len()
        || h.next_ordinal != u64::from(h.count)
    {
        return Err(corrupt());
    }
    conn.execute(
        "INSERT INTO mutable_map_header (owner, namespace, generation, entry_count, next_ordinal)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            h.owner,
            h.scope.namespace,
            h.scope.generation,
            h.count,
            h.next_ordinal
        ],
    )
    .map_err(sql_err)?;
    conn.execute(
        "INSERT INTO mutable_map_control (id, owner, namespace_watermark, retained_rows, retained_bytes)
         VALUES (1, ?1, 1, ?2, ?3)",
        params![h.owner, h.count, u64::from(h.count) * ROW_BYTES as u64],
    )
    .map_err(sql_err)?;
    let mut put = conn.prepare_cached(INSERT_ROW).map_err(sql_err)?;
    for (ordinal, &row) in (0..h.next_ordinal).zip(&seed.rows) {
        check_row(h, row, reference)?;
        if row.order.ordinal != ordinal {
            return Err(corrupt());
        }
        if reference {
            check_row_references(conn, slots, row, None, true)?;
        }
        insert_row(&mut put, row)?;
    }
    Ok(())
}

fn validate_delta(
    old: &StoreManifest,
    new: &StoreManifest,
    h: Header,
    delta: &Delta,
    inventory: Inventory,
    reference: bool,
) -> Result<Inventory, StoreError> {
    let next = delta.header;
    let deletes = delta.deletes.len();
    let puts = delta.puts.len();
    if delta.base.epoch != old.epoch
        || delta.base.header != h
        || next.owner != h.owner
        || next.scope.namespace != h.scope.namespace
        || !valid_header(next, new.slot_count)
        || next.scope.generation < h.scope.generation
        || next.next_ordinal < h.next_ordinal
        || deletes.saturating_add(puts) > ROW_ACTION_LIMIT
        || deletes * ORDER_BYTES + puts * ROW_BYTES + HEADER_BYTES > DELTA_BYTES_LIMIT
        || (next == h && puts == 0 && deletes == 0)
    {
        return Err(corrupt());
    }

    let advanced = next.scope.generation > h.scope.generation;
    if (advanced && deletes != 0)
        || delta
            .deletes
            .windows(2)
            .any(|pair| pair[0].ordinal >= pair[1].ordinal)
        || delta
            .puts
            .windows(2)
            .any(|pair| pair[0].order.ordinal >= pair[1].order.ordinal)
    {
        return Err(corrupt());
    }
    for &order in &delta.deletes {
        check_order(h, order)?;
    }
    let mut appends = 0;
    for &row in &delta.puts {
        check_row(next, row, reference)?;
        if row.order.ordinal >= h.next_ordinal {
            appends += 1;
        } else if advanced {
            return Err(corrupt());
        }
    }
    let base_count = if advanced { 0 } else { u64::from(h.count) };
    if base_count.checked_sub(deletes as u64).map(|n| n + appends) != Some(u64::from(next.count)) {
        return Err(corrupt());
    }
    let rows = inventory
        .rows
        .checked_sub(deletes as u64)
        .ok_or_else(corrupt)?
        + appends;
    if rows > HISTORY_LIMIT {
        return Err(StoreError::Unsupported(
            "mutable Map retained history limit",
        ));
    }
    Ok(Inventory {
        rows,
        bytes: rows * ROW_BYTES as u64,
    })
}

pub(crate) fn update(
    conn: &Connection,
    old: &StoreManifest,
    new: &StoreManifest,
    changes: &[Delta],
    reference: bool,
    collection: bool,
    diagnostics: TrialDiagnostics<'_>,
) -> Result<(), StoreError> {
    let (header, inventory) = read_directory(conn, old.slot_count, None, collection)?;
    let Some(h) = header else {
        return if changes.is_empty() {
            Ok(())
        } else {
            Err(corrupt())
        };
    };
    let delta = match changes {
        [delta] => delta,
        [] if valid_header(h, new.slot_count) => return Ok(()),
        _ => return Err(corrupt()),
    };
    let projected = validate_delta(old, new, h, delta, inventory, reference)?;
    let next = delta.header;
    // The caller has synchronized the dirty slots and free segments in this
    // transaction. Probe only puts, including puts after a generation clear.
    if reference {
        for &row in &delta.puts {
            check_row_references(conn, new.slot_count, row, Some(diagnostics), true)?;
        }
    }
    let diagnostics = diagnostics.counts;

    let mut remove = conn
        .prepare_cached(
            "DELETE FROM mutable_map_row WHERE namespace = ?1 AND generation = ?2 AND ordinal = ?3",
        )
        .map_err(sql_err)?;
    let mut append = conn.prepare_cached(INSERT_ROW).map_err(sql_err)?;
    let mut replace = conn
        .prepare_cached(
            "UPDATE mutable_map_row SET value_slot = ?6
         WHERE namespace = ?1 AND generation = ?2 AND ordinal = ?3 AND key = ?4 AND key_slot = ?5",
        )
        .map_err(sql_err)?;

    for &order in &delta.deletes {
        let mut counts = diagnostics.get();
        counts.entry_update_attempts += 1;
        counts.mutable_row_delete_attempts += 1;
        counts.mutable_write_payload_bytes += ORDER_BYTES as u64;
        diagnostics.set(counts);
        if remove
            .execute(params![
                order.scope.namespace,
                order.scope.generation,
                order.ordinal
            ])
            .map_err(sql_err)?
            != 1
        {
            return Err(corrupt());
        }
    }
    for &row in &delta.puts {
        let mut counts = diagnostics.get();
        counts.entry_update_attempts += 1;
        counts.mutable_row_put_attempts += 1;
        counts.mutable_write_payload_bytes += ROW_BYTES as u64;
        diagnostics.set(counts);
        if row.order.ordinal >= h.next_ordinal {
            insert_row(&mut append, row)?;
        } else if replace
            .execute(params![
                row.order.scope.namespace,
                row.order.scope.generation,
                row.order.ordinal,
                row.canonical_key,
                slot_bytes(row.key),
                slot_bytes(row.value),
            ])
            .map_err(sql_err)?
            != 1
        {
            return Err(corrupt());
        }
    }

    if h != next {
        let mut counts = diagnostics.get();
        counts.header_update_attempts += 1;
        counts.mutable_write_payload_bytes += HEADER_BYTES as u64;
        diagnostics.set(counts);
        if conn
            .execute(
                "UPDATE mutable_map_header SET generation = ?2, entry_count = ?3, next_ordinal = ?4
             WHERE owner = ?1 AND namespace = ?5",
                params![
                    next.owner,
                    next.scope.generation,
                    next.count,
                    next.next_ordinal,
                    next.scope.namespace
                ],
            )
            .map_err(sql_err)?
            != 1
        {
            return Err(corrupt());
        }
    }
    if inventory != projected {
        let mut counts = diagnostics.get();
        counts.mutable_control_update_attempts += 1;
        diagnostics.set(counts);
        if conn.execute(
            "UPDATE mutable_map_control SET retained_rows = ?1, retained_bytes = ?2 WHERE id = 1",
            params![projected.rows, projected.bytes],
        ).map_err(sql_err)? != 1 {
            return Err(corrupt());
        }
    }
    Ok(())
}

pub(crate) fn retire(
    conn: &Connection,
    old: &StoreManifest,
    header: Header,
    diagnostics: TrialDiagnostics<'_>,
) -> Result<(), StoreError> {
    let (current, _) = read_directory(conn, old.slot_count, None, true)?;
    if current != Some(header) {
        return Err(corrupt());
    }
    let mut counts = diagnostics.counts.get();
    counts.owner_retire_attempts += 1;
    counts.mutable_control_update_attempts += 1;
    diagnostics.counts.set(counts);
    if conn
        .execute(
            "DELETE FROM mutable_map_header WHERE owner = ?1",
            [header.owner],
        )
        .map_err(sql_err)?
        != 1
        || conn
            .execute(
                "UPDATE mutable_map_control SET owner = NULL WHERE id = 1",
                [],
            )
            .map_err(sql_err)?
            != 1
    {
        return Err(corrupt());
    }
    Ok(())
}

const PRUNE_OLDER_GENERATIONS: &str =
    "DELETE FROM mutable_map_row WHERE (namespace, generation, ordinal) IN (
       SELECT namespace, generation, ordinal FROM mutable_map_row
       WHERE namespace = ?1 AND generation < ?2 ORDER BY generation, ordinal LIMIT ?3
     )";
const PRUNE_RETIRED_NAMESPACE: &str =
    "DELETE FROM mutable_map_row WHERE (namespace, generation, ordinal) IN (
       SELECT namespace, generation, ordinal FROM mutable_map_row
       WHERE namespace = ?1 ORDER BY generation, ordinal LIMIT ?2
     )";

pub(crate) fn prune_retired_rows(
    conn: &Connection,
    manifest: &StoreManifest,
    limit: u32,
) -> Result<u32, StoreError> {
    let (header, _) = read_directory(conn, manifest.slot_count, None, true)?;
    // The directory admits only the bootstrap namespace. While its owner is
    // live, stop the key range at the current generation. After retirement
    // the entire namespace is eligible, regardless of slot reuse.
    let removed = if let Some(header) = header {
        conn.prepare_cached(PRUNE_OLDER_GENERATIONS)
            .map_err(sql_err)?
            .execute(params![
                header.scope.namespace,
                header.scope.generation,
                limit
            ])
    } else {
        conn.prepare_cached(PRUNE_RETIRED_NAMESPACE)
            .map_err(sql_err)?
            .execute(params![INITIAL_NAMESPACE, limit])
    }
    .map_err(sql_err)?;
    let removed = u32::try_from(removed).map_err(|_| corrupt())?;
    if removed > limit {
        return Err(corrupt());
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::StatementStatus;

    #[test]
    fn cursor_seeks_use_bounded_generation_ordinal_index_searches() {
        let conn = Connection::open_in_memory().unwrap();
        create_layout(&conn, false).unwrap();
        for (query, constraint) in [
            (RANGE_QUERY, "ordinal>?"),
            (PREDECESSOR_QUERY, "ordinal<?"),
            (SUCCESSOR_QUERY, "ordinal>?"),
        ] {
            let mut explain = conn
                .prepare(&format!("EXPLAIN QUERY PLAN {query}"))
                .unwrap();
            let plan = explain
                .query_map([1, 1, 17], |row| row.get::<_, String>(3))
                .unwrap()
                .collect::<Result<Vec<_>, _>>()
                .unwrap();
            assert_eq!(plan.len(), 1, "{plan:?}");
            assert!(
                plan[0].contains(&format!(
                    "SEARCH mutable_map_row USING PRIMARY KEY (namespace=? AND generation=? AND {constraint})"
                )),
                "{plan:?}"
            );
        }
    }

    #[test]
    fn reclamation_seeks_bound_work_even_with_a_large_live_generation() {
        fn measure(live_rows: u32) -> [i32; 4] {
            let conn = Connection::open_in_memory().unwrap();
            create_layout(&conn, true).unwrap();
            conn.execute(
                "WITH RECURSIVE ordinals(i) AS (
                   SELECT 1 UNION ALL SELECT i + 1 FROM ordinals WHERE i < ?1
                 )
                 INSERT INTO mutable_map_row
                 SELECT 1, 2, i, CAST(printf('%09d', i) AS BLOB), zeroblob(20), zeroblob(20)
                 FROM ordinals",
                [live_rows],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO mutable_map_row VALUES
                 (1, 0, 7, zeroblob(9), zeroblob(20), zeroblob(20)),
                 (1, 1, 8, zeroblob(9), zeroblob(20), zeroblob(20)),
                 (2, 0, 9, zeroblob(9), zeroblob(20), zeroblob(20))",
                [],
            )
            .unwrap();

            let mut older = conn.prepare(PRUNE_OLDER_GENERATIONS).unwrap();
            let mut retired = conn.prepare(PRUNE_RETIRED_NAMESPACE).unwrap();
            let mut steps = [0; 4];
            for (i, removed) in [1, 1, 0].into_iter().enumerate() {
                assert_eq!(older.execute([1, 2, 1]).unwrap(), removed);
                assert_eq!(older.reset_status(StatementStatus::FullscanStep), 0);
                assert_eq!(older.reset_status(StatementStatus::Sort), 0);
                steps[i] = older.reset_status(StatementStatus::VmStep);
            }
            assert_eq!(retired.execute([1, 1]).unwrap(), 1);
            assert_eq!(retired.reset_status(StatementStatus::FullscanStep), 0);
            assert_eq!(retired.reset_status(StatementStatus::Sort), 0);
            steps[3] = retired.reset_status(StatementStatus::VmStep);
            assert_eq!(
                conn.query_row("SELECT count(*) FROM mutable_map_row", [], |row| row
                    .get::<_, u32>(0))
                    .unwrap(),
                live_rows,
            );
            assert_eq!(
                conn.query_row(
                    "SELECT count(*) FROM mutable_map_row WHERE namespace = 2",
                    [],
                    |row| row.get::<_, u32>(0),
                )
                .unwrap(),
                1,
            );
            steps
        }

        let small = measure(4);
        let large = measure(50_000);
        assert_eq!(small, large);
        assert!(large.into_iter().all(|steps| (1..100).contains(&steps)));
    }
}
