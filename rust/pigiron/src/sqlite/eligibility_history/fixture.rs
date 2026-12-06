//! Unpublished cleanup against the real SQLite writer and its delivery savepoint.

use std::{num::NonZeroU64, rc::Rc};

use rusqlite::OptionalExtension;

use super::{collection, create, database_error, decode, next_owner, remove};
use crate::{
    sqlite::SqliteGroup,
    store::{
        finalization_eligibility::{Cell, CurrentIndex, Order, OwnerRange},
        incompatible_format, problem, Change, Output, StoreError, StoreErrorKind,
        FINALIZATION_CELLS_FORMAT,
    },
};

pub(crate) struct CleanupIndex {
    writer: Rc<()>,
    pub(crate) owner_seeks: u64,
}

impl CleanupIndex {
    pub(crate) fn prepare(
        group: &mut SqliteGroup<'_>,
        edits: &[Change],
    ) -> Result<Self, StoreError> {
        if group.format != FINALIZATION_CELLS_FORMAT {
            return Err(incompatible_format());
        }
        if group.connection.is_none() || group.delivery.is_some() || group.cleanup_fixture.is_some()
        {
            return Err(problem(
                StoreErrorKind::Conflict,
                "cleanup fixture requires an unprepared quiescent SQLite group",
            ));
        }
        let writer = Rc::new(());
        // Mark the writer disposable before staging anything, including on
        // the path that only installs the collection ordinal.
        group.cleanup_fixture = Some(Rc::clone(&writer));
        group.apply(|connection| {
            create(connection)?;
            super::apply_collection(connection, edits.iter().cloned().map(Ok))
        })?;
        group.stage_group(edits)?;
        Ok(Self {
            writer,
            owner_seeks: 0,
        })
    }

    fn check(&self, group: &SqliteGroup<'_>) -> Result<(), StoreError> {
        if group.connection.is_none()
            || !group
                .cleanup_fixture
                .as_ref()
                .is_some_and(|writer| Rc::ptr_eq(writer, &self.writer))
        {
            return Err(problem(
                StoreErrorKind::Stale,
                "cleanup index belongs to a different writer",
            ));
        }
        Ok(())
    }

    pub(crate) fn outputs(group: &mut SqliteGroup<'_>) -> Result<Vec<Output>, StoreError> {
        if group.connection.is_none() || group.delivery.is_some() || group.cleanup_fixture.is_none()
        {
            return Err(problem(
                StoreErrorKind::Conflict,
                "cleanup outputs require a quiescent disposable writer",
            ));
        }
        group.apply(|connection| {
            let mut query = connection
                .prepare_cached("SELECT tag, payload FROM pending_output ORDER BY ordinal")
                .map_err(database_error)?;
            let outputs = query
                .query_map([], |row| {
                    Ok(Output {
                        tag: row.get(0)?,
                        payload: row.get(1)?,
                    })
                })
                .map_err(database_error)?;
            outputs.collect::<Result<_, _>>().map_err(database_error)
        })
    }
}

impl CurrentIndex<SqliteGroup<'_>> for CleanupIndex {
    fn collection(
        &mut self,
        group: &mut SqliteGroup<'_>,
    ) -> Result<Option<NonZeroU64>, StoreError> {
        self.check(group)?;
        group.apply(collection)
    }

    fn first(
        &mut self,
        group: &mut SqliteGroup<'_>,
        through: Order,
    ) -> Result<Option<Cell>, StoreError> {
        self.check(group)?;
        group.apply(|connection| {
            connection
                .prepare_cached(
                    "SELECT ordering, owner FROM pigiron_gc_pending
                     WHERE ordering <= ?1 ORDER BY ordering LIMIT 1",
                )
                .map_err(database_error)?
                .query_row([through.encode()], decode)
                .optional()
                .map_err(database_error)?
                .transpose()
        })
    }

    fn next(
        &mut self,
        group: &mut SqliteGroup<'_>,
        range: OwnerRange,
    ) -> Result<Option<Cell>, StoreError> {
        self.check(group)?;
        self.owner_seeks += 1;
        group.apply(|connection| next_owner(connection, range))
    }

    fn consumed(&mut self, group: &mut SqliteGroup<'_>, cell: Cell) -> Result<(), StoreError> {
        self.check(group)?;
        if group.delivery.is_none() {
            return Err(problem(
                StoreErrorKind::Conflict,
                "cleanup consumption requires an active delivery",
            ));
        }
        group.apply(|connection| remove(connection, cell))
    }
}

#[cfg(test)]
mod tests;
