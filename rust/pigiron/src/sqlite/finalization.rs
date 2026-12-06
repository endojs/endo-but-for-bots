//! Exact token access in private finalization writer views.

mod image;
#[cfg(feature = "gc-queries")]
mod projection;
#[cfg(feature = "gc-queries")]
mod staged_projection;

#[cfg(feature = "gc-queries")]
pub use projection::SqliteFinalizationSource;
#[cfg(feature = "gc-queries")]
pub use staged_projection::SqliteStagedFinalizationSource;

use core::num::NonZeroU64;

use crate::heap::finalization_cells::{decode_cell_key, HELD};
use crate::store::{FinalizationTokenIndexHit, FinalizationTokenRange as TokenRange};

use super::*;

macro_rules! token_seek {
    ($lower:literal) => {
        concat!(
            "SELECT CASE WHEN length(key) = ?4 THEN key END,",
            " CASE WHEN length(value) = ?5 THEN value END",
            " FROM pigiron_finalization_cell",
            " WHERE space = ?1 AND key ",
            $lower,
            " ?2 AND key < ?3",
            " ORDER BY key LIMIT 1"
        )
    };
}

const SEEK_FIRST: &str = token_seek!(">=");
const SEEK_AFTER: &str = token_seek!(">");

impl SqliteGroup<'_> {
    fn check_finalization_view(&self) -> Result<(), StoreError> {
        #[cfg(all(any(test, feature = "native-finalization"), feature = "gc-queries"))]
        if self.format == FINALIZATION_CLEANUP_FORMAT
            && matches!(self.store.layout, Layout::FinalizationCleanup)
        {
            return Ok(());
        }
        if self.format != FINALIZATION_CELLS_FORMAT
            || !matches!(self.store.layout, Layout::FinalizationCells)
        {
            return Err(incompatible_format());
        }
        Ok(())
    }

    // The SQLite transaction and delivery savepoint already present the merged
    // view. A staged delete removes its key from the seek tree, so resuming
    // after a deleted ordinal costs the same as resuming after a live one.
    pub(crate) fn seek_finalization_token(
        &mut self,
        range: &TokenRange,
        after: Option<NonZeroU64>,
    ) -> Result<Option<FinalizationTokenIndexHit>, StoreError> {
        self.check_finalization_view()?;
        let start = after.map(|cell| range.index_key(cell));
        let store = self.store;
        self.apply(|connection| {
            let mut statement = connection
                .prepare_cached(if after.is_some() {
                    SEEK_AFTER
                } else {
                    SEEK_FIRST
                })
                .map_err(database_error)?;
            let result = statement
                .query_row(
                    params![
                        Space::Heap as u8,
                        start.as_ref().unwrap_or(range.start()).key,
                        range.end().key,
                        range.index_key_width(),
                        FinalizationTokenIndexHit::MARKER_WIDTH,
                    ],
                    |row| {
                        Ok((
                            row.get::<_, Option<Vec<u8>>>(0)?,
                            row.get::<_, Option<Vec<u8>>>(1)?,
                        ))
                    },
                )
                .optional();
            store.note_statement(&statement);
            let hit = result.map_err(database_error)?;
            store.note_read_access(
                u64::from(hit.is_some()),
                hit.as_ref().map_or(0, |(key, marker)| {
                    1 + key.as_ref().map_or(0, Vec::len) + marker.as_ref().map_or(0, Vec::len)
                }),
            );
            match hit {
                None => Ok(None),
                Some((Some(key), Some(marker))) => FinalizationTokenIndexHit::from_bounded_row(
                    range,
                    PointKey {
                        space: Space::Heap,
                        key,
                    },
                    marker,
                )
                .map(Some),
                Some(_) => Err(problem(
                    StoreErrorKind::Corrupt,
                    "invalid finalization token index width",
                )),
            }
        })
    }

    pub(crate) fn read_finalization_owner_len(
        &mut self,
        owner: NonZeroU64,
    ) -> Result<Option<usize>, StoreError> {
        self.check_finalization_view()?;
        let key = crate::heap::finalization_cells::owner_state_key(owner.into());
        let store = self.store;
        self.apply(|connection| store.read_point_length(connection, &key))
    }

    pub(crate) fn read_finalization_held_len(
        &mut self,
        key: &PointKey,
    ) -> Result<Option<usize>, StoreError> {
        self.check_finalization_view()?;
        let store = self.store;
        self.apply(|connection| {
            if key.space != Space::Heap || decode_cell_key(&key.key, HELD).is_err() {
                return Err(problem(
                    StoreErrorKind::Corrupt,
                    "invalid finalization held key",
                ));
            }
            store.read_point_length(connection, key)
        })
    }
}

#[cfg(test)]
mod tests;
