//! Mutable Map bootstrap, write admission and resident row indexes.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound::{Excluded, Unbounded};

use ironhorse_vm::trial_map::{
    successor::{
        primitive_value_allowed, reference_key, reference_value_allowed, Base, Delta, Header,
        Inventory, Order, Row, Scope,
    },
    trial_map_key, TrialMapKey,
};
use ironhorse_vm::{Kind, Payload, Slot, SlotIndex};

use crate::publication::{PublicationCommit, PublicationProfile};
use crate::store::{
    CheckpointBatch, IndexedSlotChanges, SmallState, StoreError,
    INDEXED_PUBLICATION_MAX_SMALL_BYTES, INDEXED_PUBLICATION_MAX_TRANSACTION_BYTES,
};
use crate::{Signature, SnapshotError};

const ROW_BYTES: u64 = 65;
const LIVE_CAP: u32 = 1_004_096;
const HISTORY_CAP: u64 = 4_194_304;
const HISTORY_BYTES_CAP: u64 = 260 * 1024 * 1024;

/// The fixed owner and insertion-ordered committed rows from the initializer.
pub struct MutableMapSeed {
    pub header: Header,
    pub rows: Vec<Row>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    Point,
    Cursor,
    Reference,
    Collection,
    AllocatorCollection,
    ArrayCollection,
    ArrayOwnerProof,
}

impl Mode {
    pub(crate) fn for_store(store: &dyn crate::store::HeapStore) -> Self {
        if store.supports_allocator_publication() {
            Self::AllocatorCollection
        } else if store.supports_array_owner_proof_publication() {
            Self::ArrayOwnerProof
        } else if store.supports_array_publication() {
            Self::ArrayCollection
        } else if store.supports_collection_publication() {
            Self::Collection
        } else if store.supports_reference_publication() {
            Self::Reference
        } else if store.supports_cursor_publication() {
            Self::Cursor
        } else {
            Self::Point
        }
    }

    fn reference(self) -> bool {
        matches!(
            self,
            Self::Reference
                | Self::Collection
                | Self::AllocatorCollection
                | Self::ArrayCollection
                | Self::ArrayOwnerProof
        )
    }

    fn key(self, slot: Slot) -> Option<TrialMapKey> {
        if self.reference() {
            reference_key(slot)
        } else {
            trial_map_key(slot).filter(|key| key[0] == 0)
        }
    }

    fn value_allowed(self, slot: Slot) -> bool {
        if self.reference() {
            reference_value_allowed(slot)
        } else {
            primitive_value_allowed(slot)
        }
    }
}

pub(crate) fn signature(profile: &PublicationProfile, mode: Mode) -> Signature {
    let protocol = match mode {
        Mode::Point => "IH-M4P-2",
        Mode::Cursor => "IH-M4C-1",
        Mode::Reference => "IH-M4R-1",
        Mode::Collection => "IH-M6G-1",
        Mode::AllocatorCollection => "IH-M6A-1",
        Mode::ArrayCollection => "IH-M4A-1",
        Mode::ArrayOwnerProof => "IH-M4AP-2",
    };
    let hex = profile
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    Signature::new(format!("{protocol}/{hex}"))
}

pub(crate) fn check_mode(
    store: &dyn crate::store::HeapStore,
    expected: &Signature,
    profile: &PublicationProfile,
) -> Result<(), StoreError> {
    let point = *expected == signature(profile, Mode::Point);
    let cursor = *expected == signature(profile, Mode::Cursor);
    let allocator = *expected == signature(profile, Mode::AllocatorCollection);
    let array_proof = *expected == signature(profile, Mode::ArrayOwnerProof);
    let arrays = array_proof || *expected == signature(profile, Mode::ArrayCollection);
    let collection = arrays || allocator || *expected == signature(profile, Mode::Collection);
    let reference = collection || *expected == signature(profile, Mode::Reference);
    if store.supports_array_publication() != arrays
        || store.supports_array_owner_proof_publication() != array_proof
        || store.supports_allocator_publication() != allocator
        || store.supports_collection_publication() != collection
        || store.supports_reference_publication() != reference
        || store.supports_cursor_publication() != (cursor || reference)
        || store.supports_mutable_publication() != (point || cursor || reference)
        || (reference && !store.supports_slot_records())
    {
        return Err(StoreError::Unsupported("mutable publication mode mismatch"));
    }
    Ok(())
}

fn corrupt(reason: &'static str) -> StoreError {
    StoreError::Snapshot(SnapshotError::Corrupt(reason))
}

pub(crate) fn partition_seed(
    batch: &mut CheckpointBatch,
    mode: Mode,
) -> Result<MutableMapSeed, StoreError> {
    let mut small = SmallState::decode(&batch.small)?;
    let mut candidates = small
        .collections
        .iter()
        .enumerate()
        .filter(|(_, row)| row.kind == 0 && !row.entries.is_empty());
    let (index, selected) = candidates.next().ok_or(StoreError::Unsupported(
        "mutable publication requires a nonempty Map seed",
    ))?;
    if candidates.next().is_some()
        || selected.entries.len() > LIVE_CAP as usize
        || small
            .iterators
            .iter()
            .any(|row| (5..=7).contains(&row.kind) && row.iterable == selected.owner)
    {
        return Err(StoreError::Unsupported(
            "mutable publication Map seed shape",
        ));
    }

    let collection = small.collections.remove(index);
    let scope = Scope {
        namespace: 1,
        generation: 0,
    };
    let count = collection.entries.len() as u32;
    let mut seen = BTreeSet::new();
    let rows = collection
        .entries
        .into_iter()
        .enumerate()
        .map(|(ordinal, (key, value))| {
            let canonical_key = mode
                .key(key)
                .ok_or(StoreError::Unsupported("mutable Map seed key"))?;
            if !mode.value_allowed(value) || !seen.insert(canonical_key) {
                return Err(StoreError::Unsupported("mutable Map seed entry"));
            }
            // Collection entries can carry metadata from their input slots.
            let key = match key.value {
                Payload::Number(n) if n == 0.0 => Slot::number(0.0),
                _ => Slot::of(key.kind, key.value),
            };
            Ok(Row {
                order: Order {
                    scope,
                    ordinal: ordinal as u64,
                },
                canonical_key,
                key,
                value: Slot::of(value.kind, value.value),
            })
        })
        .collect::<Result<Vec<_>, StoreError>>()?;
    batch.small = small.encode();
    Ok(MutableMapSeed {
        header: Header {
            owner: collection.owner,
            scope,
            count,
            next_ordinal: u64::from(count),
        },
        rows,
    })
}

/// Bound the logical membership work before authorizing any backend mutations.
pub(crate) fn check_allocator_projection(
    batch: &CheckpointBatch,
    old_free_len: u32,
    wide: bool,
) -> Result<(), StoreError> {
    use crate::store::{
        free_seg_count, free_seg_len, ALLOCATOR_PUBLICATION_FOREGROUND_MEMBERSHIPS,
        ALLOCATOR_PUBLICATION_MAX_FREE_ENTRIES, FREE_SEG_ENTRIES,
    };

    if old_free_len > ALLOCATOR_PUBLICATION_MAX_FREE_ENTRIES {
        return Err(StoreError::Unsupported(
            "allocator publication predecessor limit",
        ));
    }
    if batch.free_segs.is_empty() && old_free_len == batch.manifest.free_len {
        return Ok(());
    }
    // Whole removed segments are disjoint from replacements, whose indices
    // and widths have already been verified against the successor manifest.
    let retained_capacity = free_seg_count(batch.manifest.free_len) * FREE_SEG_ENTRIES;
    let mut memberships = u64::from(old_free_len.saturating_sub(retained_capacity));
    let mut packed_bytes = 0_u64;
    let mut seen =
        [false; ALLOCATOR_PUBLICATION_MAX_FREE_ENTRIES.div_ceil(FREE_SEG_ENTRIES) as usize];
    for (seg, bytes) in &batch.free_segs {
        let seen = seen
            .get_mut(*seg as usize)
            .ok_or_else(|| corrupt("allocator segment index"))?;
        if std::mem::replace(seen, true) {
            return Err(corrupt("duplicate allocator segment"));
        }
        memberships += free_seg_len(old_free_len, *seg) as u64;
        packed_bytes += bytes.len() as u64;
    }
    memberships += packed_bytes / 4;
    let limit = if wide {
        2 * ALLOCATOR_PUBLICATION_MAX_FREE_ENTRIES
    } else {
        ALLOCATOR_PUBLICATION_FOREGROUND_MEMBERSHIPS
    };
    if memberships > u64::from(limit)
        || packed_bytes > 4 * u64::from(ALLOCATOR_PUBLICATION_MAX_FREE_ENTRIES)
    {
        return Err(StoreError::Unsupported(
            "allocator publication write set limit",
        ));
    }
    Ok(())
}

pub(crate) fn check_write_set(
    batch: &CheckpointBatch,
    seed: Option<&MutableMapSeed>,
    deltas: &[Delta],
    slots: Option<&IndexedSlotChanges>,
    publication: &PublicationCommit<'_>,
    mode: Mode,
    wide_allocator: bool,
) -> Result<(), StoreError> {
    let (profile, transaction) = match publication {
        PublicationCommit::Bootstrap {
            profile,
            transaction,
        } if seed.is_some() && deltas.is_empty() && slots.is_none() => (profile, *transaction),
        PublicationCommit::Publish(request) if seed.is_none() && slots.is_some() => {
            (&request.profile, request.transaction.as_slice())
        }
        _ => return Err(StoreError::Unsupported("mutable publication write mode")),
    };
    if batch.manifest.signature != signature(profile, mode) {
        return Err(StoreError::Unsupported("mutable publication signature"));
    }
    let small_bytes = batch.small.len()
        + batch.small_updates.as_ref().map_or(0, |updates| {
            updates.iter().map(|update| update.bytes.len()).sum()
        });
    if transaction.len() > INDEXED_PUBLICATION_MAX_TRANSACTION_BYTES
        || batch.manifest.free_len
            > crate::store::indexed_publication_free_limit(mode == Mode::AllocatorCollection)
        || small_bytes > INDEXED_PUBLICATION_MAX_SMALL_BYTES
        || batch.manifest.slot_count > 16_000_000
        || batch.manifest.chunk_len > 512 * 1024 * 1024
    {
        return Err(StoreError::Unsupported(
            "mutable publication control or geometry limit",
        ));
    }
    if let (PublicationCommit::Publish(request), Some(slots)) = (publication, slots) {
        let mut heap_bytes = small_bytes;
        for (_, bytes) in batch
            .slot_pages
            .iter()
            .chain(&batch.chunk_extents)
            .chain(batch.free_segs.iter().filter(|_| !wide_allocator))
        {
            heap_bytes = heap_bytes.saturating_add(bytes.len());
        }
        // Keep the existing canonical page budget for both persistence paths.
        for &page in slots.patched_pages() {
            heap_bytes = heap_bytes.saturating_add(
                crate::store::slot_page_len(batch.manifest.slot_count, page)
                    * crate::slot_codec::SLOT_RECORD_BYTES,
            );
        }
        for (_, targets) in &batch.page_edges {
            heap_bytes = heap_bytes.saturating_add(targets.len().saturating_mul(4));
        }
        for change in slots.records() {
            heap_bytes = heap_bytes.saturating_add(change.targets.len().saturating_mul(4));
        }
        let journal_bytes = request
            .effects
            .iter()
            .fold(transaction.len(), |total, effect| {
                total.saturating_add(8).saturating_add(effect.bytes.len())
            });
        if slots.records().len() > 2_048
            || batch.page_edges.len() > 128
            || batch.chunk_extents.len() > 128
            || heap_bytes > 8 * 1024 * 1024
            || journal_bytes > crate::store::MUTABLE_PUBLICATION_MAX_METADATA_BYTES
            || request.effects.len() > 4_096
        {
            return Err(StoreError::Unsupported(
                "mutable publication write set limit",
            ));
        }
    }
    let mut delta_rows = 0;
    let mut delta_bytes = 0;
    let mut owners = BTreeSet::new();
    for delta in deltas {
        let Header {
            owner,
            scope,
            count,
            next_ordinal,
        } = delta.header;
        let old = delta.base.header;
        if !owners.insert(owner) || owner != old.owner || scope.namespace != old.scope.namespace
            || delta.base.epoch.checked_add(1) != Some(batch.manifest.epoch)
            || scope.generation < old.scope.generation || scope.generation > i64::MAX as u64
            || next_ordinal < old.next_ordinal || next_ordinal > i64::MAX as u64
            || count > LIVE_CAP || u64::from(count) > next_ordinal
            || (!delta.deletes.is_empty() && scope != old.scope)
            || delta.deletes.iter().any(|order| order.scope != scope || order.ordinal >= old.next_ordinal)
            || delta.puts.iter().any(|row| {
                row.order.scope != scope || row.order.ordinal >= next_ordinal
                    || (scope != old.scope && row.order.ordinal < old.next_ordinal)
                    || mode.key(row.key) != Some(row.canonical_key)
                    || !mode.value_allowed(row.value)
                    || (mode.reference() && (!detached(row.key) || !detached(row.value)))
                    || matches!(row.key.value, Payload::Number(n) if n.to_bits() == (-0.0f64).to_bits())
            })
        {
            return Err(corrupt("mutable publication delta shape"));
        }
        delta_rows += delta.deletes.len() + delta.puts.len();
        delta_bytes += 32 + delta.deletes.len() * 24 + delta.puts.len() * ROW_BYTES as usize;
    }
    if deltas.len() > 1 || delta_rows > 2_048 || delta_bytes > 96 * 1024 {
        return Err(StoreError::Unsupported("mutable Map delta limit"));
    }
    Ok(())
}

fn detached(slot: Slot) -> bool {
    slot.next.is_null()
        && slot.id == 0
        && slot.flag == 0
        && !matches!(slot.value, Payload::Number(n)
            if n.to_bits() != ironhorse_vm::value::canonicalize_nan(n).to_bits())
}

pub(crate) fn check_reference_key(key: TrialMapKey) -> Result<(), StoreError> {
    let payload = u64::from_be_bytes(key[1..].try_into().unwrap());
    let canonical = match key[0] {
        0 => reference_key(Slot::number(f64::from_bits(payload))),
        1 => u32::try_from(payload).ok().and_then(|index| {
            reference_key(Slot::of(
                Kind::Reference,
                Payload::Reference(SlotIndex(index)),
            ))
        }),
        _ => None,
    };
    if canonical != Some(key) {
        return Err(corrupt("invalid mutable Map reference key"));
    }
    Ok(())
}

pub(crate) fn check_selected_reference_row(
    row: &Row,
    requested: Option<TrialMapKey>,
) -> Result<(), StoreError> {
    if reference_key(row.key) != Some(row.canonical_key)
        || !reference_value_allowed(row.value)
        || !detached(row.key)
        || !detached(row.value)
        || matches!(row.key.value, Payload::Number(n) if n.to_bits() == (-0.0f64).to_bits())
        || requested.is_some_and(|key| key != row.canonical_key)
    {
        return Err(corrupt("invalid mutable Map reference row"));
    }
    Ok(())
}

/// Validate both reference positions, without reading the target bodies.
pub(crate) fn check_reference_locators(
    row: &Row,
    mut live_instance: impl FnMut(u32) -> bool,
) -> Result<(), StoreError> {
    for slot in [row.key, row.value] {
        if let Payload::Reference(index) = slot.value {
            if !live_instance(index.0) {
                return Err(corrupt("invalid mutable Map reference locator"));
            }
        }
    }
    Ok(())
}

type GenerationRows = (BTreeMap<u64, Row>, BTreeMap<TrialMapKey, u64>);

/// Retained generations remain present, with independent ordinal and key indexes.
#[derive(Default)]
pub(crate) struct ResidentMap {
    header: Option<Header>,
    namespace_watermark: u64,
    generations: BTreeMap<u64, GenerationRows>,
    physical_rows: u64,
}

impl ResidentMap {
    pub(crate) fn header(&self) -> Result<Header, StoreError> {
        self.header
            .ok_or_else(|| corrupt("missing mutable Map header"))
    }

    pub(crate) fn live_header(&self) -> Option<Header> {
        self.header
    }

    pub(crate) fn retire(&mut self) {
        self.header = None;
    }

    pub(crate) fn inventory(&self) -> Inventory {
        Inventory {
            rows: self.physical_rows,
            bytes: self.physical_rows * ROW_BYTES,
        }
    }

    pub(crate) fn records(
        &self,
        base: Base,
        epoch: u64,
    ) -> Result<Option<&GenerationRows>, StoreError> {
        if base.epoch != epoch {
            return Err(StoreError::EpochMismatch {
                expected: base.epoch,
                found: epoch,
            });
        }
        if base.header != self.header()? || base.header.scope.namespace != self.namespace_watermark
        {
            return Err(corrupt("mutable Map base header mismatch"));
        }
        Ok(self.generations.get(&base.header.scope.generation))
    }

    pub(crate) fn check_changes(&self, deltas: &[Delta], epoch: u64) -> Result<u64, StoreError> {
        let mut physical_rows = self.physical_rows;
        for delta in deltas {
            let old = self.records(delta.base, epoch)?;
            let mut live = if delta.header.scope == delta.base.header.scope {
                delta.base.header.count
            } else {
                0
            };
            let mut deleted = BTreeSet::new();
            for order in &delta.deletes {
                if !old.is_some_and(|(rows, _)| rows.contains_key(&order.ordinal))
                    || !deleted.insert(order.ordinal)
                {
                    return Err(corrupt("invalid resident Map deletion"));
                }
                live -= 1;
                physical_rows -= 1;
            }
            let mut keys = BTreeSet::new();
            let mut ordinals = BTreeSet::new();
            for row in &delta.puts {
                let ordinal = row.order.ordinal;
                if !keys.insert(row.canonical_key) || !ordinals.insert(ordinal) {
                    return Err(corrupt("duplicate resident Map put"));
                }
                if ordinal < delta.base.header.next_ordinal {
                    let existing = old.and_then(|(rows, _)| rows.get(&ordinal));
                    if deleted.contains(&ordinal)
                        || !existing.is_some_and(|prior| prior.canonical_key == row.canonical_key)
                    {
                        return Err(corrupt("invalid resident Map replacement"));
                    }
                } else {
                    if delta.header.scope == delta.base.header.scope
                        && old.is_some_and(|(_, keys)| {
                            keys.get(&row.canonical_key)
                                .is_some_and(|ordinal| !deleted.contains(ordinal))
                        })
                    {
                        return Err(corrupt("resident Map repeated key"));
                    }
                    live += 1;
                    physical_rows += 1;
                }
            }
            if live != delta.header.count {
                return Err(corrupt("resident Map count mismatch"));
            }
        }
        if physical_rows > HISTORY_CAP || physical_rows * ROW_BYTES > HISTORY_BYTES_CAP {
            return Err(StoreError::Unsupported(
                "mutable Map retained inventory limit",
            ));
        }
        Ok(physical_rows)
    }

    pub(crate) fn apply(
        &mut self,
        seed: Option<&MutableMapSeed>,
        deltas: &[Delta],
        physical_rows: u64,
    ) {
        if let Some(seed) = seed {
            self.header = Some(seed.header);
            self.namespace_watermark = seed.header.scope.namespace;
            let (rows, keys) = self
                .generations
                .entry(seed.header.scope.generation)
                .or_default();
            for row in &seed.rows {
                rows.insert(row.order.ordinal, *row);
                keys.insert(row.canonical_key, row.order.ordinal);
            }
            self.physical_rows = u64::from(seed.header.count);
            return;
        }
        self.physical_rows = physical_rows;
        for delta in deltas {
            self.header = Some(delta.header);
            let (rows, keys) = self
                .generations
                .entry(delta.header.scope.generation)
                .or_default();
            for order in &delta.deletes {
                let row = rows.remove(&order.ordinal).expect("verified deletion");
                keys.remove(&row.canonical_key);
            }
            for row in &delta.puts {
                rows.insert(row.order.ordinal, *row);
                keys.insert(row.canonical_key, row.order.ordinal);
            }
        }
    }

    pub(crate) fn neighbor(
        &self,
        base: Base,
        epoch: u64,
        ordinal: u64,
        before: bool,
    ) -> Result<Option<Order>, StoreError> {
        let Some((rows, _)) = self.records(base, epoch)? else {
            return Ok(None);
        };
        let row = if before {
            rows.range(..ordinal).next_back()
        } else {
            rows.range((Excluded(ordinal), Unbounded)).next()
        };
        Ok(row.map(|(_, row)| row.order))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::machine::MachineSnapshot;
    use crate::store::image_to_batch;
    use crate::CommitToken;
    use ironhorse_vm::{parse_symbols, Interp};

    #[test]
    fn allocator_membership_quote_rejects_duplicate_segment_indices() {
        let image = Interp::new()
            .snapshot_image(&Signature::new("allocator-projection-shape"))
            .unwrap();
        let mut batch = image_to_batch(&image, 1, CommitToken::ZERO);
        batch.manifest.free_len = 1;
        batch.free_segs = vec![
            (0, 1_u32.to_be_bytes().to_vec()),
            (0, 2_u32.to_be_bytes().to_vec()),
        ];
        assert!(matches!(
            check_allocator_projection(&batch, 0, true),
            Err(StoreError::Snapshot(SnapshotError::Corrupt(
                "duplicate allocator segment"
            )))
        ));
        // This helper guards its absolute allocator segment range. The
        // shared checkpoint verifier checks the candidate's smaller range.
        let first_out_of_range =
            crate::store::free_seg_count(crate::store::ALLOCATOR_PUBLICATION_MAX_FREE_ENTRIES);
        batch.free_segs = vec![(first_out_of_range, 2_u32.to_be_bytes().to_vec())];
        assert!(matches!(
            check_allocator_projection(&batch, 0, true),
            Err(StoreError::Snapshot(SnapshotError::Corrupt(
                "allocator segment index"
            )))
        ));
    }

    #[test]
    fn allocator_membership_quote_counts_removed_and_replaced_segments() {
        use crate::store::FREE_SEG_ENTRIES;

        let image = Interp::new()
            .snapshot_image(&Signature::new("allocator-projection-quote"))
            .unwrap();
        let mut batch = image_to_batch(&image, 1, CommitToken::ZERO);
        let old_len = 3 * FREE_SEG_ENTRIES;
        batch.manifest.free_len = old_len;
        batch.free_segs = Vec::new();
        // No replacement: a large existing inventory is free to retain.
        check_allocator_projection(&batch, old_len, false).unwrap();
        // LIFO pops replace one full old segment with 4095 IDs and remove
        // one or two old IDs in the following segment. Both fit the policy.
        batch.manifest.free_len = 2 * FREE_SEG_ENTRIES - 1;
        batch.free_segs = vec![(
            1,
            crate::store::encode_free_seg(&(1..FREE_SEG_ENTRIES).collect::<Vec<_>>()),
        )];
        for removed in [1, 2] {
            check_allocator_projection(&batch, 2 * FREE_SEG_ENTRIES + removed, false).unwrap();
        }

        // Count both the replaced full segment and the shortened one, plus
        // the removed tail. An extra old membership crosses the exact limit.
        batch.manifest.free_len = 3 * FREE_SEG_ENTRIES - 1;
        batch.free_segs = vec![
            (
                1,
                crate::store::encode_free_seg(&(1..=FREE_SEG_ENTRIES).collect::<Vec<_>>()),
            ),
            (
                2,
                crate::store::encode_free_seg(
                    &(FREE_SEG_ENTRIES + 1..2 * FREE_SEG_ENTRIES).collect::<Vec<_>>(),
                ),
            ),
        ];
        check_allocator_projection(&batch, 3 * FREE_SEG_ENTRIES + 1, false).unwrap();
        assert!(matches!(
            check_allocator_projection(&batch, 3 * FREE_SEG_ENTRIES + 2, false),
            Err(StoreError::Unsupported(
                "allocator publication write set limit"
            ))
        ));
        check_allocator_projection(&batch, 3 * FREE_SEG_ENTRIES + 2, true).unwrap();
    }

    #[test]
    fn seed_entries_use_canonical_point_slots() {
        let source = "globalThis.m = new Map(); \
                      for (let i = 0; i < 10; i++) m.set(i, i); \
                      m.set(-0, -0); m.set(NaN, NaN);";
        let mut interp = Interp::new();
        let (bytes, names) = ironhorse_compile::compile_atoms(source).unwrap();
        let code = interp.relink_crank(&bytes, &parse_symbols(&names)).unwrap();
        assert!(interp.run(&code).completed);
        let image = interp
            .snapshot_image(&Signature::new("mutable-seed-slots"))
            .unwrap();
        let mut batch = image_to_batch(&image, 1, CommitToken::ZERO);
        let seed = partition_seed(&mut batch, Mode::Point).unwrap();

        assert_eq!(seed.rows.len(), 11);
        for row in &seed.rows {
            assert_eq!(row.key, Slot::of(row.key.kind, row.key.value));
            assert_eq!(row.value, Slot::of(row.value.kind, row.value.value));
        }
        let zero = seed.rows[0];
        assert_eq!(
            zero.canonical_key,
            trial_map_key(Slot::number(0.0)).unwrap()
        );
        assert!(!matches!(zero.key.value, Payload::Number(n) if n.is_sign_negative()));
        assert_eq!(zero.value, Slot::number(-0.0));
        let nan = seed.rows[10];
        assert_eq!(nan.key, Slot::number(f64::NAN));
        assert_eq!(nan.value, Slot::number(f64::NAN));
    }

    fn resident_baseline() -> (ResidentMap, Delta, Row) {
        let header = Header {
            owner: 1,
            scope: Scope {
                namespace: 1,
                generation: 0,
            },
            count: 1,
            next_ordinal: 1,
        };
        let key = Slot::number(1.0);
        let row = Row {
            order: Order {
                scope: header.scope,
                ordinal: 0,
            },
            canonical_key: trial_map_key(key).unwrap(),
            key,
            value: Slot::number(11.0),
        };
        let mut map = ResidentMap::default();
        map.apply(
            Some(&MutableMapSeed {
                header,
                rows: vec![row],
            }),
            &[],
            0,
        );
        let delta = Delta {
            base: Base { epoch: 1, header },
            header,
            deletes: Vec::new(),
            puts: Vec::new(),
        };
        (map, delta, row)
    }

    #[test]
    fn unseeded_resident_map_refuses_header_read() {
        assert!(matches!(
            ResidentMap::default().header(),
            Err(StoreError::Snapshot(SnapshotError::Corrupt(
                "missing mutable Map header"
            )))
        ));
    }

    #[test]
    fn resident_map_refuses_duplicate_deletion_and_put() {
        let (map, baseline, row) = resident_baseline();
        let mut deletion = baseline.clone();
        deletion.header.count = 0;
        deletion.deletes.push(row.order);
        assert_eq!(
            map.check_changes(std::slice::from_ref(&deletion), 1)
                .unwrap(),
            0
        );
        deletion.deletes.push(row.order);
        assert!(matches!(
            map.check_changes(&[deletion], 1),
            Err(StoreError::Snapshot(SnapshotError::Corrupt(
                "invalid resident Map deletion"
            )))
        ));

        let mut put = baseline;
        put.puts.push(row);
        assert_eq!(map.check_changes(std::slice::from_ref(&put), 1).unwrap(), 1);
        put.puts.push(row);
        assert!(matches!(
            map.check_changes(&[put], 1),
            Err(StoreError::Snapshot(SnapshotError::Corrupt(
                "duplicate resident Map put"
            )))
        ));
    }

    #[test]
    fn resident_map_refuses_replacement_with_a_different_key() {
        let (map, mut delta, row) = resident_baseline();
        let key = Slot::number(2.0);
        delta.puts.push(Row {
            key,
            canonical_key: trial_map_key(key).unwrap(),
            ..row
        });
        assert!(matches!(
            map.check_changes(&[delta], 1),
            Err(StoreError::Snapshot(SnapshotError::Corrupt(
                "invalid resident Map replacement"
            )))
        ));
    }

    #[test]
    fn resident_map_refuses_appending_an_already_live_key() {
        let (map, mut delta, mut row) = resident_baseline();
        row.order.ordinal = delta.header.next_ordinal;
        delta.header.next_ordinal += 1;
        delta.header.count += 1;
        delta.puts.push(row);
        assert!(matches!(
            map.check_changes(&[delta], 1),
            Err(StoreError::Snapshot(SnapshotError::Corrupt(
                "resident Map repeated key"
            )))
        ));
    }

    #[test]
    fn resident_map_refuses_a_count_that_disagrees_with_row_actions() {
        let (map, mut delta, row) = resident_baseline();
        delta.deletes.push(row.order);
        assert!(matches!(
            map.check_changes(&[delta], 1),
            Err(StoreError::Snapshot(SnapshotError::Corrupt(
                "resident Map count mismatch"
            )))
        ));
    }

    #[test]
    fn write_admission_refuses_a_put_outside_the_next_ordinal() {
        use crate::publication::{PublicationHead, PublicationRequest};
        use crate::store::{prepare_indexed_slot_pages, MemoryStore};

        let (_, mut delta, mut row) = resident_baseline();
        let profile = [7; 32];
        let signature = signature(&profile, Mode::Point);
        let image = Interp::new().snapshot_image(&signature).unwrap();
        let batch = image_to_batch(&image, 2, CommitToken::ZERO);
        let store = MemoryStore::new_mutable_publication();
        let (_, _, slots) = prepare_indexed_slot_pages(
            &store,
            batch.manifest.slot_count,
            batch.manifest.slot_count,
            std::iter::empty(),
        )
        .unwrap();
        let request = PublicationRequest {
            expected: PublicationHead {
                heap: CommitToken::ZERO,
                revision: 1,
            },
            profile,
            id: [0; 16],
            input_count: 0,
            input_digest: [0; 32],
            effects: Vec::new(),
            transaction: Vec::new(),
        };
        let publication = PublicationCommit::Publish(&request);
        check_write_set(
            &batch,
            None,
            std::slice::from_ref(&delta),
            Some(&slots),
            &publication,
            Mode::Point,
            false,
        )
        .unwrap();

        row.order.ordinal = delta.header.next_ordinal;
        delta.puts.push(row);
        assert!(matches!(
            check_write_set(
                &batch,
                None,
                &[delta],
                Some(&slots),
                &publication,
                Mode::Point,
                false,
            ),
            Err(StoreError::Snapshot(SnapshotError::Corrupt(
                "mutable publication delta shape"
            )))
        ));
    }
}
