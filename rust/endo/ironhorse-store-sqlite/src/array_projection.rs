//! Pair the derived ordinary Array rows with the canonical checkpoint.

use ironhorse_snapshot::image::{decode_ordinary_array_rows, encode_arguments_array_rows};
use ironhorse_snapshot::store::{ArrayProjectionTransition, INDEXED_PUBLICATION_MAX_SMALL_BYTES};
use ironhorse_snapshot::store_sections::{split_small_state, SectionUpdate, SmallSection};
use ironhorse_snapshot::{
    decode_slot, SnapshotError, StoreError, StoreManifest, SLOT_RECORD_BYTES,
};
use ironhorse_vm::{Kind, Payload, Slot, SlotIndex};
use rusqlite::{params, Connection, Transaction};

use super::{
    array_owner_proof, indexed_array, indexed_publication_generation, sql_err, trial_map,
    SqliteHeapStore,
};

const GENERATION: &str = "native-publication:indexed-arrays:generation";

fn corrupt(reason: &'static str) -> StoreError {
    StoreError::Snapshot(SnapshotError::Corrupt(reason))
}

pub(super) fn check_generation(
    conn: &Connection,
    manifest: &StoreManifest,
) -> Result<(), StoreError> {
    let present: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM meta WHERE key = ?1 AND value = ?2)",
            params![GENERATION, &indexed_publication_generation(manifest)[..]],
            |row| row.get(0),
        )
        .map_err(sql_err)?;
    if !present {
        return Err(corrupt("indexed Array generation mismatch"));
    }
    Ok(())
}

fn advance(tx: &Transaction<'_>, manifest: &StoreManifest) -> Result<(), StoreError> {
    tx.execute(
        "INSERT INTO meta (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![GENERATION, &indexed_publication_generation(manifest)[..]],
    )
    .map_err(sql_err)?;
    Ok(())
}

pub(super) fn bootstrap(
    tx: &Transaction<'_>,
    meter: &indexed_array::ReadMeter,
    small: &[u8],
    proof: bool,
    manifest: &StoreManifest,
) -> Result<(), StoreError> {
    let sections = split_small_state(small)?;
    let arrays = decode_ordinary_array_rows(
        sections[SmallSection::Arrays.id() as usize],
        sections[SmallSection::ArgumentsBrands.id() as usize],
    )?;
    indexed_array::install(tx)?;
    indexed_array::apply_delta(tx, meter, &[], &arrays)?;
    if proof {
        array_owner_proof::bootstrap(tx, &arrays, manifest)?;
        let arguments = encode_arguments_array_rows(
            sections[SmallSection::Arrays.id() as usize],
            sections[SmallSection::ArgumentsBrands.id() as usize],
        )?;
        array_owner_proof::write_arguments(tx, &arguments)?;
    }
    advance(tx, manifest)
}

pub(super) fn update(
    tx: &Transaction<'_>,
    diagnostics: trial_map::TrialDiagnostics<'_>,
    updates: &[SectionUpdate],
    transition: Option<&ArrayProjectionTransition<'_>>,
    proof: bool,
    before: &StoreManifest,
    after: &StoreManifest,
) -> Result<(), StoreError> {
    check_generation(tx, before)?;
    if proof {
        update_proof_arguments(tx, updates)?;
    }
    if let Some(transition) = transition {
        indexed_array::apply_delta(tx, diagnostics.counts, transition.previous, transition.next)?;
        if proof {
            array_owner_proof::update(tx, transition.previous, transition.next, before, after)?;
        }
        return advance(tx, after);
    }

    let changed = |section| {
        updates
            .iter()
            .find(|u| u.section == section)
            .map(|u| u.bytes.as_slice())
    };
    let arrays = changed(SmallSection::Arrays);
    let arguments = changed(SmallSection::ArgumentsBrands);
    if arrays.is_some() || arguments.is_some() {
        let read = |section: SmallSection| -> Result<Vec<u8>, StoreError> {
            tx.query_row(
                "SELECT bytes FROM small_sections WHERE id = ?1 AND length(bytes) <= ?2",
                params![section.id(), INDEXED_PUBLICATION_MAX_SMALL_BYTES],
                |row| row.get(0),
            )
            .map_err(sql_err)
        };
        let old_arrays = read(SmallSection::Arrays)?;
        diagnostics.record_access(trial_map::TrialReadAccess::SmallSection {
            id: SmallSection::Arrays.id(),
            bytes: old_arrays.len(),
        });
        let old_arguments = read(SmallSection::ArgumentsBrands)?;
        let previous = decode_ordinary_array_rows(&old_arrays, &old_arguments)?;
        let next = decode_ordinary_array_rows(
            arrays.unwrap_or(&old_arrays),
            arguments.unwrap_or(&old_arguments),
        )?;
        indexed_array::apply_delta(tx, diagnostics.counts, &previous, &next)?;
        if proof {
            array_owner_proof::update(tx, &previous, &next, before, after)?;
        }
    } else if proof {
        array_owner_proof::update(tx, &[], &[], before, after)?;
    }
    advance(tx, after)
}

fn update_proof_arguments(
    tx: &Transaction<'_>,
    updates: &[SectionUpdate],
) -> Result<(), StoreError> {
    let changed = |section| {
        updates
            .iter()
            .find(|update| update.section == section)
            .map(|update| update.bytes.as_slice())
    };
    let arrays = changed(SmallSection::Arrays);
    let arguments = changed(SmallSection::ArgumentsBrands);
    if arrays.is_none() && arguments.is_none() {
        return Ok(());
    }
    let read = |section: SmallSection| -> Result<Vec<u8>, StoreError> {
        tx.query_row(
            "SELECT bytes FROM small_sections WHERE id=?1 AND length(bytes)<=?2",
            params![section.id(), INDEXED_PUBLICATION_MAX_SMALL_BYTES],
            |row| row.get(0),
        )
        .map_err(sql_err)
    };
    let old_arguments;
    let arguments = match arguments {
        Some(bytes) => bytes,
        None => {
            old_arguments = read(SmallSection::ArgumentsBrands)?;
            &old_arguments
        }
    };
    let old_arrays;
    let arrays = match arrays {
        Some(bytes) => bytes,
        None if arguments == [0, 0, 0, 0] => &[0, 0, 0, 0],
        None => {
            old_arrays = read(SmallSection::Arrays)?;
            &old_arrays
        }
    };
    array_owner_proof::write_arguments(tx, &encode_arguments_array_rows(arrays, arguments)?)
}

/// Validate the selected value using the same stored slot and arena coordinates as
/// the resident bulk restore. Only the selected reference or symbol descriptor is read.
pub(super) fn check_value(
    store: &SqliteHeapStore,
    manifest: &StoreManifest,
    value: Slot,
) -> Result<(), StoreError> {
    let live = |index: SlotIndex| -> Result<(), StoreError> {
        if index.is_null()
            || index.0 >= manifest.slot_count
            || (manifest.free_len != 0 && trial_map::committed_slot_is_free(store, index.0)?)
        {
            return Err(corrupt("indexed Array value points outside live slots"));
        }
        Ok(())
    };
    let chunk = |offset: ironhorse_vm::value::ChunkOffset| {
        // Four bytes of size precede a chunk payload in the store format.
        if offset.is_null() || !(4..=manifest.chunk_len).contains(&u64::from(offset.0)) {
            return Err(corrupt("indexed Array chunk coordinate"));
        }
        Ok(())
    };
    let target = |index: SlotIndex| -> Result<Slot, StoreError> {
        live(index)?;
        let bytes = trial_map::read_slot_record(store, index.0)?;
        if bytes.len() != SLOT_RECORD_BYTES {
            return Err(corrupt("indexed Array target width"));
        }
        let record = decode_slot(&bytes).map_err(|_| corrupt("indexed Array target encoding"))?;
        let mut links = Ok(());
        record.each_ref_slot(|link| {
            if links.is_ok() && !link.is_null() {
                links = live(link);
            }
        });
        links?;
        Ok(record)
    };
    match (value.kind, value.value) {
        (Kind::Undefined | Kind::Null, Payload::None)
        | (Kind::Boolean, Payload::Boolean(_))
        | (Kind::Integer, Payload::Integer(_))
        | (Kind::Number, Payload::Number(_)) => Ok(()),
        (Kind::String, Payload::String(off)) | (Kind::BigInt, Payload::BigInt(off)) => chunk(off),
        (Kind::Reference, Payload::Reference(index)) => {
            let slot = target(index)?;
            if slot.kind == Kind::Instance
                && matches!(slot.value, Payload::None | Payload::Reference(_))
            {
                Ok(())
            } else {
                Err(corrupt("indexed Array target is not an instance"))
            }
        }
        (Kind::Symbol, Payload::Reference(index)) => match target(index)? {
            Slot {
                kind: Kind::Undefined,
                value: Payload::None,
                ..
            } => Ok(()),
            Slot {
                kind: Kind::String,
                value: Payload::String(off),
                ..
            } => chunk(off),
            _ => Err(corrupt("indexed Array symbol descriptor")),
        },
        _ => Err(corrupt("invalid indexed Array value")),
    }
}
