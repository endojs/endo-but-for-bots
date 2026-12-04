//! Versioned durable positions in the current logical inventory.

use std::{path::Path, sync::Arc};

use crate::{
    sqlite::{
        inventory::bookmark::decode_fields, InventoryBookmarkProgress, InventoryBookmarkStep,
        InventoryWork,
    },
    store::{incompatible_format, is_canonical_frontier},
};

use super::{
    check_path, corrupt, decode_space, mask_pack, matches_current_format, pack, stale, Binding,
    CommittedRead, Head, InventoryBudget, InventorySourceId, Layout, LogicalInventoryCursor,
    PointKey, PointTable, Position, Space, SqliteStore, StoreError, PACKED_SET_LAYOUT,
};

const MAGIC: &[u8; 4] = b"PIB\x02";
const HEADER_LEN: usize = 40;
const FIELD_COUNT: usize = 6;
const FRAME_LEN: usize = HEADER_LEN + 8 * FIELD_COUNT;
const LAYOUT: u8 = PACKED_SET_LAYOUT as u8;

impl SqliteStore {
    /// Capture a current logical inventory position for the same source and exact head.
    ///
    /// The bookmark is a trusted position hint. It confers no proof of prefix coverage.
    pub fn logical_inventory_bookmark(
        &self,
        expected: &Head,
        source: InventorySourceId,
        cursor: &LogicalInventoryCursor,
        budget: InventoryBudget,
    ) -> InventoryBookmarkStep<Vec<u8>> {
        self.with_logical_bookmark(expected, budget, |read| {
            let (position, key) = encode_position(&cursor.position);
            let fields = bookmark_fields(&self.path, expected, key);
            let width = fields
                .iter()
                .try_fold(FRAME_LEN, |width, field| width.checked_add(field.len()))
                .ok_or_else(invalid)?;
            if !reserve_bookmark(read, width)? {
                return Ok(None);
            }
            if !cursor.binding.matches(source, &self.path, expected) {
                return Err(stale());
            }
            let mut bytes = Vec::with_capacity(width);
            bytes.extend_from_slice(MAGIC);
            bytes.push(LAYOUT);
            bytes.extend_from_slice(&position);
            bytes.extend_from_slice(&source.0);
            for field in fields {
                bytes.extend_from_slice(&(field.len() as u64).to_be_bytes());
                bytes.extend_from_slice(field);
            }
            Ok(Some(bytes))
        })
    }

    /// Restore an exclusive current logical inventory cursor from trusted bytes.
    ///
    /// The next inventory step validates any referenced pack position against the source.
    /// A restored cursor does not certify that a preceding point was ever visited.
    pub fn restore_logical_inventory_bookmark(
        &self,
        expected: &Head,
        source: InventorySourceId,
        bytes: &[u8],
        budget: InventoryBudget,
    ) -> InventoryBookmarkStep<LogicalInventoryCursor> {
        self.with_logical_bookmark(expected, budget, |read| {
            if !reserve_bookmark(read, bytes.len())? {
                return Ok(None);
            }
            let position = decode(bytes, &self.path, expected, source)?;
            Ok(Some(LogicalInventoryCursor {
                binding: Arc::new(Binding {
                    source,
                    path: self.path.clone(),
                    head: expected.clone(),
                }),
                position,
            }))
        })
    }

    fn with_logical_bookmark<T>(
        &self,
        expected: &Head,
        budget: InventoryBudget,
        process: impl FnOnce(&mut CommittedRead<'_>) -> Result<Option<T>, StoreError>,
    ) -> InventoryBookmarkStep<T> {
        if matches!(self.layout, Layout::WeakCollections) {
            return InventoryBookmarkStep {
                progress: Err(incompatible_format()),
                work: InventoryWork::default(),
            };
        }
        let (progress, work) = self.with_committed_read(expected, budget, |read| {
            if !self.check_logical_inventory_layout(expected, true, read)? {
                return Ok(None);
            }
            check_path(&self.path)?;
            process(read)
        });
        InventoryBookmarkStep {
            progress: progress.map(|value| match value.flatten() {
                Some(value) => InventoryBookmarkProgress::Ready(value),
                None => InventoryBookmarkProgress::Deferred,
            }),
            work,
        }
    }
}

fn reserve_bookmark(read: &mut CommittedRead<'_>, width: usize) -> Result<bool, StoreError> {
    let charge = (width as u64).checked_mul(2).ok_or_else(invalid)?;
    Ok(read.reserve(1, charge))
}

fn bookmark_fields<'a>(path: &'a Path, head: &'a Head, key: &'a [u8]) -> [&'a [u8]; FIELD_COUNT] {
    [
        path.as_os_str().as_encoded_bytes(),
        head.format_version.as_bytes(),
        head.revision.as_bytes(),
        head.frontier.as_bytes(),
        &head.consumer,
        key,
    ]
}

fn encode_position(position: &Position) -> ([u8; 3], &[u8]) {
    match position {
        Position::Record(None) => ([0, 0, 0], &[]),
        Position::Record(Some(key)) => ([0, 1, key.space as u8], &key.key),
        Position::Collection(None) => ([1, 0, 0], &[]),
        Position::Collection(Some(key)) => ([1, 1, key.space as u8], &key.key),
        Position::Pack(pack::Position::Start) => ([2, 0, 0], &[]),
        Position::Pack(pack::Position::AfterRow(key)) => ([2, 2, 0], key),
        Position::Pack(pack::Position::Within {
            representative,
            after_slot,
        }) => ([2, 3, *after_slot], representative),
    }
}

fn decode(
    bytes: &[u8],
    path: &Path,
    expected: &Head,
    source: InventorySourceId,
) -> Result<Position, StoreError> {
    let (header, body) = bytes.split_at_checked(HEADER_LEN).ok_or_else(invalid)?;
    if &header[..4] != MAGIC || header[4] > LAYOUT {
        return Err(invalid());
    }
    let fields: [&[u8]; FIELD_COUNT] = decode_fields(body).ok_or_else(invalid)?;
    let format = std::str::from_utf8(fields[1]).map_err(|_| invalid())?;
    let frontier = std::str::from_utf8(fields[3]).map_err(|_| invalid())?;
    if fields[0].is_empty()
        || !matches_current_format(format)
        || fields[2].is_empty()
        || std::str::from_utf8(fields[2]).is_err()
        || !is_canonical_frontier(frontier)
    {
        return Err(invalid());
    }
    let position = decode_position(header[5], header[6], header[7], fields[5])?;
    if header[4] != LAYOUT
        || header[8..] != source.0
        || fields[..5] != bookmark_fields(path, expected, &[])[..5]
    {
        return Err(stale());
    }
    let own_key = |(space, key): (Space, &[u8])| PointKey {
        space,
        key: key.to_vec(),
    };
    Ok(match position {
        BorrowedPosition::Record(key) => Position::Record(key.map(own_key)),
        BorrowedPosition::Collection(key) => Position::Collection(key.map(own_key)),
        BorrowedPosition::Pack(position) => Position::Pack(position),
    })
}

enum BorrowedPosition<'a> {
    Record(Option<(Space, &'a [u8])>),
    Collection(Option<(Space, &'a [u8])>),
    Pack(pack::Position),
}

fn decode_position(
    phase: u8,
    variant: u8,
    selector: u8,
    key: &[u8],
) -> Result<BorrowedPosition<'_>, StoreError> {
    use BorrowedPosition::{Collection, Pack, Record};

    Ok(match (phase, variant, selector) {
        (0, 0, 0) if key.is_empty() => Record(None),
        (1, 0, 0) if key.is_empty() => Collection(None),
        (2, 0, 0) if key.is_empty() => Pack(pack::Position::Start),
        (0 | 1, 1, selector) => {
            let space = decode_space(selector.into()).ok_or_else(invalid)?;
            let route = Layout::PackedSet.table_for(space, key.first().copied());
            match (phase, route) {
                (0, PointTable::Record) => Record(Some((space, key))),
                (1, PointTable::Collection) => Collection(Some((space, key))),
                _ => return Err(invalid()),
            }
        }
        (2, 2, 0) => Pack(pack::Position::AfterRow(representative(key)?)),
        (2, 3, 0..=14) => {
            let representative = representative(key)?;
            if selector == 0 && representative[17] != 0 && representative[18..] == [0; 8] {
                return Err(invalid());
            }
            Pack(pack::Position::Within {
                representative,
                after_slot: selector,
            })
        }
        _ => return Err(invalid()),
    })
}

fn representative(key: &[u8]) -> Result<mask_pack::Key, StoreError> {
    let key = key.try_into().map_err(|_| invalid())?;
    if !mask_pack::is_canonical(key) {
        return Err(invalid());
    }
    Ok(key)
}

fn invalid() -> StoreError {
    corrupt("invalid current logical inventory bookmark")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v2_codec_preserves_non_numeric_revision_raw_path_and_unbounded_frontier() {
        let path = Path::new("/database//current.sqlite");
        let head = Head {
            format_version: "56+consumer-invoke-1".into(),
            revision: " 雪\0current ".into(),
            frontier: "18446744073709551616000".into(),
            consumer: vec![0, 255],
        };
        let source = InventorySourceId([0xa1; 32]);
        let mut bytes = b"PIB\x02\x03\x00\x01\x00".to_vec();
        bytes.extend_from_slice(&[0xa1; 32]);
        for bytes_in_field in [
            b"/database//current.sqlite".as_slice(),
            b"56+consumer-invoke-1",
            " 雪\0current ".as_bytes(),
            b"18446744073709551616000",
            &[0, 255],
            &[],
        ] {
            bytes.extend_from_slice(&(bytes_in_field.len() as u64).to_be_bytes());
            bytes.extend_from_slice(bytes_in_field);
        }
        let position = decode(&bytes, path, &head, source).unwrap();
        assert_eq!(encode_position(&position), ([0, 1, 0], &[][..]));
        let normalized = Path::new("/database/current.sqlite");
        assert!(
            matches!(decode(&bytes, normalized, &head, source), Err(error) if error == stale())
        );
        bytes.push(0);
        assert!(matches!(decode(&bytes, path, &head, source), Err(error) if error == invalid()));
    }

    #[test]
    fn v2_positions_validate_physical_routes_and_reserved_pack_slots() {
        let mut representative = [0; 26];
        representative[0] = 0x1a;
        representative[8] = 1;
        representative[17] = 1;
        assert!(decode_position(2, 2, 0, &representative).is_ok());
        assert!(decode_position(2, 3, 0, &representative).is_err());
        assert!(decode_position(2, 3, 1, &representative).is_ok());
        assert!(decode_position(2, 3, 15, &representative).is_err());
        representative[8] = 0;
        assert!(decode_position(2, 2, 0, &representative).is_err());
        assert!(decode_position(0, 1, 1, &[3]).is_err());
        assert!(decode_position(1, 1, 1, &[3]).is_ok());
        assert!(decode_position(1, 1, 0, &[3]).is_err());
    }
}
