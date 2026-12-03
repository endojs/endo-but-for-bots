//! Companion and receiver checks for Array Iterator, String Iterator and StringData.

use std::{collections::HashMap, ops::Range};

use super::{
    companion, corrupt, u32_record, value_edge, InventoryPoint, ObjectId, PointEdge, PointRole,
    ScriptProfile, StoreError,
};
use crate::heap::{
    array_iterator::{ArrayIteratorCursor, CURSOR_PREFIX as ARRAY_CURSOR},
    string_iterator::{self, Cursor, CURSOR_PREFIX as STRING_CURSOR, SOURCE_PREFIX},
    string_object::{CHUNK_UNITS, MAX_STRING_UNITS, STRING_DATA_PREFIX},
};

pub(super) enum IteratorRecord<'a> {
    ArrayHeader,
    StringHeader,
    StringDataHeader(u32),
    ArrayCursor {
        owner: ObjectId,
        receiver: Option<PointEdge>,
    },
    StringCursor {
        owner: ObjectId,
        cursor: Option<Cursor>,
    },
    Chunk {
        owner: ObjectId,
        source: bool,
        number: u32,
        bytes: &'a [u8],
    },
}

impl IteratorRecord<'_> {
    pub(super) fn is_companion(&self) -> bool {
        matches!(
            self,
            Self::ArrayCursor { .. } | Self::StringCursor { .. } | Self::Chunk { .. }
        )
    }
}

pub(super) fn classify<'a>(
    prefix: u8,
    key: &[u8],
    record: &'a [u8],
    profile: ScriptProfile,
) -> Result<Option<(PointRole, IteratorRecord<'a>)>, StoreError> {
    if !matches!(
        prefix,
        ARRAY_CURSOR | STRING_CURSOR | SOURCE_PREFIX | STRING_DATA_PREFIX
    ) {
        return Ok(None);
    }
    let (owner, suffix) = key
        .split_at_checked(8)
        .ok_or_else(|| corrupt("short iterator or StringData key"))?;
    let owner = ObjectId::read(owner)?;
    let detail = match (prefix, suffix) {
        (ARRAY_CURSOR, []) => IteratorRecord::ArrayCursor {
            owner,
            receiver: ArrayIteratorCursor::decode(record, profile)?
                .and_then(|cursor| value_edge(cursor.receiver)),
        },
        (STRING_CURSOR, []) => IteratorRecord::StringCursor {
            owner,
            cursor: Cursor::decode(record)?,
        },
        (SOURCE_PREFIX | STRING_DATA_PREFIX, _) => {
            let number = u32_record(suffix)?;
            if number as usize >= MAX_STRING_UNITS / CHUNK_UNITS as usize
                || record.is_empty()
                || record.len() > 2 * CHUNK_UNITS as usize
                || !record.len().is_multiple_of(2)
            {
                return Err(corrupt("invalid iterator or StringData chunk"));
            }
            IteratorRecord::Chunk {
                owner,
                source: prefix == SOURCE_PREFIX,
                number,
                bytes: record,
            }
        }
        _ => return Err(corrupt("invalid iterator cursor key")),
    };
    let edges = match &detail {
        IteratorRecord::ArrayCursor { receiver, .. } => receiver.iter().cloned().collect(),
        _ => vec![],
    };
    Ok(Some((companion(owner, edges), detail)))
}

struct StringState<'a> {
    header: usize,
    backing: StringBacking<'a>,
    chunks: HashMap<u32, (usize, &'a [u8])>,
}

enum StringBacking<'a> {
    Wrapper(u32),
    Iterator(Option<(usize, Option<&'a Cursor>)>),
}

impl StringState<'_> {
    fn chunk_range(&self) -> Option<(u32, Range<u32>)> {
        let (length, start) = match self.backing {
            StringBacking::Wrapper(length) => (length, 0),
            StringBacking::Iterator(Some((_, Some(cursor)))) => {
                (cursor.length, cursor.first_chunk())
            }
            StringBacking::Iterator(Some((_, None))) => (0, 0),
            StringBacking::Iterator(None) => return None,
        };
        Some((length, start..length.div_ceil(CHUNK_UNITS)))
    }

    fn check(&self, unresolved: &mut [bool]) -> bool {
        let Some((_, range)) = self.chunk_range() else {
            unresolved[self.header] = true;
            return false;
        };
        // Every indexed chunk has a distinct in-range number and the required
        // width, so a count proves coverage without walking missing indices.
        if self.chunks.len() != range.len() {
            unresolved[self.header] = true;
        }
        if let StringBacking::Iterator(Some((index, Some(cursor)))) = self.backing {
            if cursor.offset > 0 && cursor.offset < cursor.length {
                let word = |offset| {
                    self.chunks
                        .get(&(offset / CHUNK_UNITS))
                        .map(|(_, chunk)| string_iterator::unit(chunk, offset))
                };
                unresolved[index] |= match (word(cursor.offset - 1), word(cursor.offset)) {
                    (Some(previous), Some(current)) => {
                        string_iterator::is_leading(previous)
                            && string_iterator::is_trailing(current)
                    }
                    _ => true,
                };
            }
            return !unresolved[index];
        }
        true
    }
}

impl<'a> StringState<'a> {
    fn add_chunk(&mut self, number: u32, index: usize, bytes: &'a [u8]) -> bool {
        let Some((length, range)) = self.chunk_range() else {
            return false;
        };
        if !range.contains(&number) {
            return false;
        }
        let units = (length - number * CHUNK_UNITS).min(CHUNK_UNITS);
        if bytes.len() != (2 * units) as usize {
            return false;
        }
        self.chunks.insert(number, (index, bytes));
        true
    }
}

pub(super) fn select(
    points: &[InventoryPoint<'_>],
    unresolved: &mut [bool],
    has_target: impl Fn(&PointEdge) -> bool,
) -> Vec<(ObjectId, usize)> {
    let mut arrays = HashMap::new();
    let mut strings = HashMap::new();
    for (index, (_, role, details)) in points.iter().enumerate() {
        let PointRole::ObjectHeader { owner, .. } = role else {
            continue;
        };
        let backing = match details.iterator {
            Some(IteratorRecord::ArrayHeader) => {
                arrays.insert(*owner, index);
                continue;
            }
            Some(IteratorRecord::StringHeader) => StringBacking::Iterator(None),
            Some(IteratorRecord::StringDataHeader(length)) => StringBacking::Wrapper(length),
            _ => continue,
        };
        strings.insert(
            *owner,
            StringState {
                header: index,
                backing,
                chunks: HashMap::new(),
            },
        );
    }

    let mut owned = Vec::new();
    for (index, (_, _, details)) in points.iter().enumerate() {
        match &details.iterator {
            Some(IteratorRecord::ArrayCursor { owner, receiver }) => {
                let has_owner = arrays.remove(owner).is_some();
                unresolved[index] = !has_owner || !receiver.iter().all(&has_target);
                if !unresolved[index] {
                    owned.push((*owner, index));
                }
            }
            Some(IteratorRecord::StringCursor { owner, cursor }) => {
                if let Some(StringState {
                    backing: StringBacking::Iterator(slot),
                    ..
                }) = strings.get_mut(owner)
                {
                    *slot = Some((index, cursor.as_ref()));
                    owned.push((*owner, index));
                } else {
                    unresolved[index] = true;
                }
            }
            _ => {}
        }
    }
    for index in arrays.into_values() {
        unresolved[index] = true;
    }

    for (index, (_, _, details)) in points.iter().enumerate() {
        let Some(IteratorRecord::Chunk {
            owner,
            source,
            number,
            bytes,
        }) = details.iterator.as_ref()
        else {
            continue;
        };
        let valid_chunk = strings
            .get_mut(owner)
            .filter(|state| *source == matches!(state.backing, StringBacking::Iterator(_)))
            .is_some_and(|state| state.add_chunk(*number, index, bytes));
        if !valid_chunk {
            unresolved[index] = true;
        }
    }
    for (owner, state) in strings {
        // A missing suffix reports incomplete coverage. If the cursor itself
        // is invalid, none of its indexed chunks has a validated owner path.
        let valid_cursor = state.check(unresolved);
        for (index, _) in state.chunks.into_values() {
            if valid_cursor {
                owned.push((owner, index));
            } else {
                unresolved[index] = true;
            }
        }
    }
    owned
}
