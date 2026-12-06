//! Durable exclusive positions for the key-order native inventory.

use std::io::ErrorKind;

use super::{
    incompatible_format, problem, Arc, Head, InventoryBudget, InventoryCursor, InventoryWork,
    Layout, Meter, PointKey, PointTable, Space, SqliteStore, StoreError, StoreErrorKind,
    HEAD_LENGTH_BYTES,
};

const MAGIC: [u8; 4] = *b"PIB\x01";
const FIELD_COUNT: usize = 5;
const FIXED_BYTES: usize = 40 + FIELD_COUNT * 8;

/// The embedding's unique name for one native checkpoint lineage.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct InventorySourceId(pub [u8; 32]);

/// Result of capturing or restoring an inventory position.
pub enum InventoryBookmarkProgress<T> {
    Deferred,
    Ready(T),
}

/// Bookmark outcome and charged logical inventory work.
pub struct InventoryBookmarkStep<T> {
    pub progress: Result<InventoryBookmarkProgress<T>, StoreError>,
    pub work: InventoryWork,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum BookmarkLayout {
    Shared = 0,
    Map = 1,
    MapAndSet = 2,
    PackedSet = 3,
}

impl SqliteStore {
    pub(super) fn bookmark_layout(&self) -> Option<BookmarkLayout> {
        if self.inventory_locator_fixture {
            return None;
        }
        Some(match self.layout {
            Layout::Shared => BookmarkLayout::Shared,
            Layout::Map => BookmarkLayout::Map,
            Layout::MapAndSet => BookmarkLayout::MapAndSet,
            Layout::PackedSet => BookmarkLayout::PackedSet,
            Layout::WeakCollections | Layout::FinalizationCells | Layout::FinalizationCleanup => {
                return None
            }
        })
    }

    /// Check the binding of a projection even when its scan has no cursor.
    pub(in crate::sqlite) fn validate_projection_source(
        &self,
        expected: &Head,
        budget: InventoryBudget,
    ) -> InventoryBookmarkStep<()> {
        let mut meter = Meter {
            budget,
            work: InventoryWork::default(),
        };
        let progress = (|| {
            if !can_begin(&meter, HEAD_LENGTH_BYTES) {
                return Ok(InventoryBookmarkProgress::Deferred);
            }
            self.bookmark_layout().ok_or_else(incompatible_format)?;
            Ok(match self.bookmark_head(expected, &mut meter)? {
                Some(_) => InventoryBookmarkProgress::Ready(()),
                None => InventoryBookmarkProgress::Deferred,
            })
        })();
        InventoryBookmarkStep {
            progress,
            work: meter.work,
        }
    }

    /// Capture a key-order inventory cursor for the current format 16 head.
    ///
    /// The caller owns the path and keeps it bound to the same physical layout
    /// and lineage while using the cursor and bookmark. Assign a distinct source
    /// token when replacing the lineage, even with identical head metadata.
    /// The result is a position only and is not authenticated.
    pub fn inventory_bookmark(
        &self,
        expected: &Head,
        source: InventorySourceId,
        cursor: &InventoryCursor,
        budget: InventoryBudget,
    ) -> InventoryBookmarkStep<Vec<u8>> {
        let mut meter = Meter {
            budget,
            work: InventoryWork::default(),
        };
        let progress = (|| {
            if !can_begin(&meter, FIXED_BYTES as u64) {
                return Ok(InventoryBookmarkProgress::Deferred);
            }
            let layout = self.bookmark_layout().ok_or_else(incompatible_format)?;
            let key = cursor.after.as_ref().map(|point| point.key.as_slice());
            let fields = self.bookmark_fields(expected, key);
            let width = fields
                .iter()
                .try_fold(FIXED_BYTES, |width, field| width.checked_add(field.len()))
                .ok_or_else(invalid_bookmark)?;
            if width as u64 > meter.remaining_bytes() {
                return Ok(InventoryBookmarkProgress::Deferred);
            }
            meter.work.logical_bytes += width as u64;
            if cursor.layout != Some(layout)
                || cursor.path.as_os_str().as_encoded_bytes() != fields[0]
                || cursor.revision.as_bytes() != fields[1]
            {
                return Err(stale_bookmark());
            }
            if self.bookmark_head(expected, &mut meter)?.is_none() {
                return Ok(InventoryBookmarkProgress::Deferred);
            }
            let mut bytes = Vec::with_capacity(width);
            let table = match cursor.table {
                PointTable::Record => 0,
                PointTable::Collection => 1,
                PointTable::WeakMembership
                | PointTable::WeakValue
                | PointTable::FinalizationCell
                | PointTable::FinalizationHeld => return Err(incompatible_format()),
            };
            bytes.extend(MAGIC);
            bytes.extend([
                layout as u8,
                table,
                cursor.space as u8,
                u8::from(key.is_some()),
            ]);
            bytes.extend(source.0);
            for field in fields {
                bytes.extend((field.len() as u64).to_be_bytes());
                bytes.extend_from_slice(field);
            }
            Ok(InventoryBookmarkProgress::Ready(bytes))
        })();
        InventoryBookmarkStep {
            progress,
            work: meter.work,
        }
    }

    /// Restore a private exclusive cursor from trusted position bytes.
    ///
    /// The encoded bytes are charged before parsing; only a validated position
    /// is copied. Replaying the same bookmark repeats its continuation under
    /// the same source, path and head. It gives no evidence of prior coverage.
    pub fn restore_inventory_bookmark(
        &self,
        expected: &Head,
        source: InventorySourceId,
        bytes: &[u8],
        budget: InventoryBudget,
    ) -> InventoryBookmarkStep<InventoryCursor> {
        let mut meter = Meter {
            budget,
            work: InventoryWork::default(),
        };
        let progress = (|| {
            if !can_begin(&meter, bytes.len() as u64) {
                return Ok(InventoryBookmarkProgress::Deferred);
            }
            meter.work.logical_bytes += bytes.len() as u64;
            let layout = self.bookmark_layout().ok_or_else(incompatible_format)?;
            let position = decode(bytes, layout, source)?;
            let expected_fields = self.bookmark_fields(expected, position.key);
            if position.fields != expected_fields {
                return Err(stale_bookmark());
            }
            let Some(observed) = self.bookmark_head(expected, &mut meter)? else {
                return Ok(InventoryBookmarkProgress::Deferred);
            };
            let space = position.space;
            Ok(InventoryBookmarkProgress::Ready(InventoryCursor {
                path: Arc::new(self.path.clone()),
                revision: observed.revision,
                layout: Some(layout),
                table: position.table,
                space,
                after: position.key.map(|key| PointKey {
                    space,
                    key: key.to_vec(),
                }),
            }))
        })();
        InventoryBookmarkStep {
            progress,
            work: meter.work,
        }
    }

    fn bookmark_fields<'a>(
        &'a self,
        head: &'a Head,
        key: Option<&'a [u8]>,
    ) -> [&'a [u8]; FIELD_COUNT] {
        [
            self.path.as_os_str().as_encoded_bytes(),
            head.revision.as_bytes(),
            head.frontier.as_bytes(),
            &head.consumer,
            key.unwrap_or_default(),
        ]
    }

    fn bookmark_head(
        &self,
        expected: &Head,
        meter: &mut Meter,
    ) -> Result<Option<Head>, StoreError> {
        if !can_begin(meter, HEAD_LENGTH_BYTES) {
            return Ok(None);
        }
        match std::fs::metadata(&self.path) {
            Ok(metadata) if metadata.is_file() => {}
            Ok(_) => return Err(stale_bookmark()),
            Err(error) if error.kind() == ErrorKind::NotFound => return Err(stale_bookmark()),
            Err(error) => return Err(problem(StoreErrorKind::Storage, error.to_string())),
        }
        if !meter.reserve_probe(HEAD_LENGTH_BYTES) {
            return Ok(None);
        }
        self.read_transaction(|transaction| {
            let observed = self.inventory_head(transaction, expected, None, meter)?;
            if observed.is_none() || !self.check_inventory_layout(transaction, meter)? {
                return Ok(None);
            }
            Ok(observed)
        })
    }
}

fn can_begin(meter: &Meter, width: u64) -> bool {
    meter.budget.record_operations > 0
        && meter.budget.logical_bytes > 0
        && width <= meter.remaining_bytes()
}

struct Position<'a> {
    table: PointTable,
    space: Space,
    key: Option<&'a [u8]>,
    fields: [&'a [u8]; FIELD_COUNT],
}

fn decode(
    bytes: &[u8],
    layout: BookmarkLayout,
    source: InventorySourceId,
) -> Result<Position<'_>, StoreError> {
    let (header, body) = bytes.split_at_checked(40).ok_or_else(invalid_bookmark)?;
    if header[..4] != MAGIC || header[4] > BookmarkLayout::PackedSet as u8 {
        return Err(invalid_bookmark());
    }
    let table = match header[5] {
        0 => PointTable::Record,
        1 => PointTable::Collection,
        _ => return Err(invalid_bookmark()),
    };
    let space = match header[6] {
        0 => Space::Root,
        1 => Space::Heap,
        2 => Space::Code,
        3 => Space::Execution,
        4 => Space::Allocation,
        _ => return Err(invalid_bookmark()),
    };
    let fields: [&[u8]; FIELD_COUNT] = decode_fields(body).ok_or_else(invalid_bookmark)?;
    let key = match header[7] {
        0 if fields[4].is_empty() && space != Space::Root => None,
        1 => Some(fields[4]),
        _ => return Err(invalid_bookmark()),
    };
    if matches!(table, PointTable::Collection) && (space != Space::Heap || header[4] == 0) {
        return Err(invalid_bookmark());
    }
    if header[4] != layout as u8 || header[8..] != source.0 {
        return Err(stale_bookmark());
    }
    Ok(Position {
        table,
        space,
        key,
        fields,
    })
}

pub(in crate::sqlite) fn decode_fields<const N: usize>(mut bytes: &[u8]) -> Option<[&[u8]; N]> {
    let mut fields = [&[][..]; N];
    for field in &mut fields {
        let (width, rest) = bytes.split_at_checked(8)?;
        let width = usize::try_from(u64::from_be_bytes(width.try_into().ok()?)).ok()?;
        (*field, bytes) = rest.split_at_checked(width)?;
    }
    bytes.is_empty().then_some(fields)
}

fn invalid_bookmark() -> StoreError {
    problem(StoreErrorKind::Corrupt, "invalid native inventory bookmark")
}

fn stale_bookmark() -> StoreError {
    problem(
        StoreErrorKind::Stale,
        "native inventory bookmark disagrees with its source",
    )
}
