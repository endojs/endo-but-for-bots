//! Private cleanup against the real SQLite writer and its delivery savepoint.

use std::{num::NonZeroU64, rc::Rc};

use rusqlite::{Connection, OptionalExtension};

use super::{
    apply_collection, collection, create, database_error, decode, next, next_owner, remove,
};
use crate::{
    sqlite::SqliteGroup,
    store::{
        finalization_eligibility::{history::HistoryView, Cell, CurrentIndex, Order, OwnerRange},
        finalization_inventory::trace::prepare_collection,
        incompatible_format, problem, Output, StoreError, StoreErrorKind,
        FINALIZATION_CELLS_FORMAT,
    },
    vm::{CollectionInput, DeliveryProgress},
};

struct WriterHistory<'a>(&'a Connection);

impl HistoryView for WriterHistory<'_> {
    fn last_collection(&self) -> Result<Option<NonZeroU64>, StoreError> {
        collection(self.0)
    }

    fn next_pending(&self, after: Option<Order>) -> Result<Option<Cell>, StoreError> {
        next(self.0, after)
    }
}

pub(crate) struct CleanupIndex {
    writer: Rc<()>,
    pub(crate) owner_seeks: u64,
}

impl CleanupIndex {
    pub(crate) fn current(group: &mut SqliteGroup<'_>) -> Result<Self, StoreError> {
        let Some(writer) = group.cleanup_fixture.clone() else {
            return Self::bind(group);
        };
        let index = Self {
            writer,
            owner_seeks: 0,
        };
        index.check_entry(group)?;
        Ok(index)
    }

    pub(crate) fn bind(group: &mut SqliteGroup<'_>) -> Result<Self, StoreError> {
        group.store.layout.check_profile(group.format)?;
        let fresh = match group.format {
            FINALIZATION_CELLS_FORMAT => true,
            crate::store::FINALIZATION_CLEANUP_FORMAT => false,
            _ => return Err(incompatible_format()),
        };
        if group.connection.is_none() || group.delivery.is_some() || group.cleanup_fixture.is_some()
        {
            return Err(problem(
                StoreErrorKind::Conflict,
                "cleanup fixture requires an unprepared quiescent SQLite group",
            ));
        }
        let writer = Rc::new(());
        // Bind the exact writer before creating or reattaching to history.
        // The ordinary publication entry refuses every bound writer.
        group.cleanup_fixture = Some(Rc::clone(&writer));
        if fresh {
            group.apply(create)?;
        } else {
            let store = group.store;
            group.apply(|db| {
                super::check_schema(db)?;
                store.check_cleanup_clock(db)?;
                super::track_pending_edits(db)
            })?;
        }
        Ok(Self {
            writer,
            owner_seeks: 0,
        })
    }

    pub(crate) fn collect(
        &mut self,
        group: &mut SqliteGroup<'_>,
        _: CollectionInput,
        budget: u64,
    ) -> Result<DeliveryProgress, StoreError> {
        self.check_entry(group)?;
        let (progress, edits) = {
            let inventory = group.registration_inventory()?;
            let history = WriterHistory(group.connection.as_ref().expect("checked writer"));
            prepare_collection(&inventory, &history, budget)?
        };
        let Some(edits) = edits else {
            return Ok(progress);
        };

        group.begin_delivery()?;
        let installed = (|| {
            let connection = group.connection.as_ref().expect("active writer");
            apply_collection(connection, edits.iter())?;
            // Reuse normal record routing but leave recovery to the delivery
            // savepoint. The public stage path would close the outer writer.
            let profile = crate::program_wire::execution_profile_for_format(group.format);
            for row in edits.iter() {
                let change = row?;
                let changes = std::slice::from_ref(&change);
                SqliteGroup::stage_records(
                    group.store,
                    connection,
                    changes,
                    &mut group.mask_cache,
                )?;
                if let Some(profile) = profile {
                    group.profile_checks.stage(profile, changes, true);
                }
            }
            group.finish_delivery()
        })();
        if let Err(error) = installed {
            // A backend failure can already have closed the writer. If it
            // remains live, unwind both the SQL history and point changes.
            if group.connection.is_some() && group.delivery.is_some() {
                if let Err(rollback) = group.discard_delivery() {
                    return Err(problem(
                        rollback.kind,
                        format!("{error}; collection delivery rollback failed: {rollback}"),
                    ));
                }
            }
            return Err(error);
        }
        Ok(progress)
    }

    pub(crate) fn completed(group: &SqliteGroup<'_>) -> u64 {
        group.completed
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
        if group.connection.is_none()
            || group.delivery.is_some()
            || (group.cleanup_fixture.is_none()
                && group.format != crate::store::FINALIZATION_CLEANUP_FORMAT)
        {
            return Err(problem(
                StoreErrorKind::Conflict,
                "cleanup outputs require a quiescent trial writer",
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
    fn check_entry(&self, group: &SqliteGroup<'_>) -> Result<(), StoreError> {
        self.check(group)?;
        if group.delivery.is_some() || group.completed == u64::MAX {
            return Err(problem(
                StoreErrorKind::Conflict,
                "SQLite input slot is unavailable",
            ));
        }
        Ok(())
    }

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
