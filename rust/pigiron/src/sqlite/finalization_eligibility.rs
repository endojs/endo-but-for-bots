//! Diagnostic ordered SQLite scratch for caller-supplied eligibility locators.
//!
//! The source token and cursor have no cleanup authority. A successor layout
//! needs its own integration with authenticated source completeness, mark
//! closure, and delivery transactions before using these access paths for
//! cleanup. This module does not read or modify a checkpoint.

use std::{cell::Cell as Flag, num::NonZeroU64, rc::Rc};

use rusqlite::{params, Connection, OptionalExtension, Row};

use crate::store::{
    finalization_eligibility::{Cell, Job, Order, OwnerRange, QueryError},
    gc_queries::{Budget, Work},
    problem, StoreError, StoreErrorKind,
};

use super::database_error;

const SCHEMA: &str = "
CREATE TABLE eligible (
    ordering BLOB PRIMARY KEY CHECK (length(ordering) = 16),
    owner BLOB NOT NULL CHECK (length(owner) = 8),
    ordinal BLOB GENERATED ALWAYS AS (substr(ordering, 9)) VIRTUAL UNIQUE
) STRICT, WITHOUT ROWID;
CREATE INDEX eligible_by_owner ON eligible (owner, ordering);";

const VAT_FIRST: &str = "SELECT ordering, owner FROM eligible
    WHERE ordering <= ?1 ORDER BY ordering LIMIT 1";
const OWNER_FIRST: &str = "SELECT ordering, owner FROM eligible
    WHERE owner = ?1 AND ordering <= ?2 ORDER BY ordering LIMIT 1";
const OWNER_RESUME: &str = "SELECT ordering, owner FROM eligible
    WHERE owner = ?1 AND ordering > ?2 AND ordering <= ?3 ORDER BY ordering LIMIT 1";

/// An identity and inclusive cutoff for one diagnostic input. Invalidate it
/// when discarding the input. This token says nothing about source completeness
/// or reachability.
pub struct DiagnosticEligibilitySource {
    through: Order,
    live: Flag<bool>,
}

impl DiagnosticEligibilitySource {
    pub fn new(through: Order) -> Self {
        Self {
            through,
            live: Flag::new(true),
        }
    }

    pub fn invalidate(&self) {
        self.live.set(false);
    }
}

/// One disposable SQLite workspace over explicitly supplied locators.
/// Its results describe the supplied rows and subsequent diagnostic edits.
pub struct SqliteEligibilityDiagnostic<'source> {
    connection: Connection,
    source: &'source DiagnosticEligibilitySource,
    identity: Rc<()>,
    lost: bool,
}

/// A private cursor for one diagnostic source and one SQLite workspace.
pub struct DiagnosticEligibilityCursor {
    job: Job,
    workspace: Rc<()>,
}

impl DiagnosticEligibilityCursor {
    pub fn owner(&self) -> NonZeroU64 {
        self.job.owner()
    }
}

#[derive(Debug)]
pub enum EligibilityProgress<T> {
    Deferred,
    Ready(T),
}

pub struct EligibilityStep<T> {
    pub outcome: Result<EligibilityProgress<T>, StoreError>,
    pub work: Work,
}

impl<'source> SqliteEligibilityDiagnostic<'source> {
    /// Install supplied locators as one private transaction. Input errors,
    /// duplicate ordinals, and keys beyond the inclusive cutoff abort setup.
    /// Exhaustion describes only the supplied data.
    pub fn from_supplied_cells(
        source: &'source DiagnosticEligibilitySource,
        cells: impl IntoIterator<Item = Result<Cell, StoreError>>,
    ) -> Result<Self, StoreError> {
        if !source.live.get() {
            return Err(stale());
        }
        let mut connection = Connection::open("").map_err(database_error)?;
        connection.execute_batch(SCHEMA).map_err(database_error)?;
        let transaction = connection.transaction().map_err(database_error)?;
        {
            let mut insert = transaction
                .prepare("INSERT INTO eligible (ordering, owner) VALUES (?1, ?2)")
                .map_err(database_error)?;
            for cell in cells {
                let cell = cell?;
                if cell.order > source.through {
                    return Err(corrupt("eligibility locator beyond diagnostic cutoff"));
                }
                insert
                    .execute(params![cell.order.encode(), cell.owner.get().to_be_bytes()])
                    .map_err(|error| match &error {
                        rusqlite::Error::SqliteFailure(code, _)
                            if code.code == rusqlite::ErrorCode::ConstraintViolation =>
                        {
                            corrupt("duplicate or invalid eligibility locator")
                        }
                        _ => database_error(error),
                    })?;
            }
        }
        if !source.live.get() {
            return Err(stale());
        }
        transaction.commit().map_err(database_error)?;
        Ok(Self {
            connection,
            source,
            identity: Rc::new(()),
            lost: false,
        })
    }

    /// Budget for one scope check and one bounded table or covering-index
    /// seek. Includes owner prefix, two ordering bounds, and one locator.
    pub const SEEK_ALLOWANCE: Budget = Budget {
        record_operations: 2,
        logical_bytes: 8 + 16 + 16 + 24,
    };

    /// Choose one registry from the first vat-wide locator in the diagnostic.
    pub fn start_diagnostic_job(
        &self,
        source: &DiagnosticEligibilitySource,
        limit: NonZeroU64,
        budget: Budget,
    ) -> EligibilityStep<Option<DiagnosticEligibilityCursor>> {
        seek_with_budget(budget, || {
            self.check(source)?;
            let job = Job::admit(source.through, limit, |through| self.seek_vat(through))
                .map_err(query_error)?;
            Ok(job.map(|job| self.bind(job)))
        })
    }

    /// Seek the job owner on the current private overlay, strictly after the
    /// previous selection even if that registration has since been removed.
    /// The continuation is prospective. Keep the previous cursor if the
    /// associated diagnostic removal fails.
    pub fn next_diagnostic_cell(
        &self,
        source: &DiagnosticEligibilitySource,
        job: &DiagnosticEligibilityCursor,
        budget: Budget,
    ) -> EligibilityStep<Option<(Cell, DiagnosticEligibilityCursor)>> {
        seek_with_budget(budget, || {
            self.check(source)?;
            if !Rc::ptr_eq(&self.identity, &job.workspace) {
                return Err(stale());
            }
            let selection = job
                .job
                .next(|range| self.seek_owner(range))
                .map_err(query_error)?;
            Ok(selection.map(|(cell, continuation)| (cell, self.bind(continuation))))
        })
    }

    /// Apply exact eligible-cell removals from consumption or unregister.
    /// All removals in the batch must designate current eligible locators.
    /// SQLite updates both views atomically. On a successfully rolled back
    /// error, callers may retry with the previous cursor and unchanged index.
    /// If commit or rollback fails, the workspace is stale and must be rebuilt.
    pub fn remove(
        &mut self,
        source: &DiagnosticEligibilitySource,
        cells: &[Cell],
    ) -> Result<(), StoreError> {
        self.check(source)?;
        let transaction = self.connection.transaction().map_err(database_error)?;
        let result = (|| {
            let mut remove = transaction
                .prepare_cached("DELETE FROM eligible WHERE ordering = ?1 AND owner = ?2")
                .map_err(database_error)?;
            for cell in cells {
                let count = remove
                    .execute(params![cell.order.encode(), cell.owner.get().to_be_bytes()])
                    .map_err(database_error)?;
                if count != 1 {
                    return Err(corrupt("eligibility removal did not match current locator"));
                }
            }
            Ok(())
        })();
        let finish = if result.is_ok() {
            transaction.commit()
        } else {
            transaction.rollback()
        };
        if let Err(error) = finish {
            self.lost = true;
            return Err(database_error(error));
        }
        result
    }

    fn bind(&self, job: Job) -> DiagnosticEligibilityCursor {
        DiagnosticEligibilityCursor {
            job,
            workspace: self.identity.clone(),
        }
    }

    fn check(&self, source: &DiagnosticEligibilitySource) -> Result<(), StoreError> {
        if self.lost || !core::ptr::eq(self.source, source) || !source.live.get() {
            return Err(stale());
        }
        Ok(())
    }

    fn seek_vat(&self, through: Order) -> Result<Option<Cell>, StoreError> {
        let mut statement = self
            .connection
            .prepare_cached(VAT_FIRST)
            .map_err(database_error)?;
        decode(statement.query_row([through.encode()], read_row))
    }

    fn seek_owner(&self, range: OwnerRange) -> Result<Option<Cell>, StoreError> {
        let owner = range.owner.get().to_be_bytes();
        let through = range.through.encode();
        let mut statement = self
            .connection
            .prepare_cached(if range.after.is_some() {
                OWNER_RESUME
            } else {
                OWNER_FIRST
            })
            .map_err(database_error)?;
        let result = match range.after {
            Some(after) => statement.query_row(params![owner, after.encode(), through], read_row),
            None => statement.query_row(params![owner, through], read_row),
        };
        decode(result)
    }
}

type EncodedCell = ([u8; 16], [u8; 8]);

fn read_row(row: &Row<'_>) -> rusqlite::Result<EncodedCell> {
    Ok((row.get(0)?, row.get(1)?))
}

fn decode(result: rusqlite::Result<EncodedCell>) -> Result<Option<Cell>, StoreError> {
    let Some((ordering, owner)) = result.optional().map_err(database_error)? else {
        return Ok(None);
    };
    let order = Order::decode(&ordering).ok_or_else(|| corrupt("invalid eligibility order"))?;
    let owner = NonZeroU64::new(u64::from_be_bytes(owner))
        .ok_or_else(|| corrupt("invalid eligible registry owner"))?;
    Ok(Some(Cell { owner, order }))
}

fn seek_with_budget<T>(
    budget: Budget,
    seek: impl FnOnce() -> Result<T, StoreError>,
) -> EligibilityStep<T> {
    let work = SqliteEligibilityDiagnostic::SEEK_ALLOWANCE;
    if budget.record_operations < work.record_operations
        || budget.logical_bytes < work.logical_bytes
    {
        return EligibilityStep {
            outcome: Ok(EligibilityProgress::Deferred),
            work: Work::default(),
        };
    }
    EligibilityStep {
        outcome: seek().map(EligibilityProgress::Ready),
        work,
    }
}

fn query_error(error: QueryError<StoreError>) -> StoreError {
    match error {
        QueryError::Index(error) => error,
        QueryError::OutsideScope => corrupt("eligibility locator outside query scope"),
    }
}

fn corrupt(message: &str) -> StoreError {
    problem(StoreErrorKind::Corrupt, message)
}

fn stale() -> StoreError {
    problem(StoreErrorKind::Stale, "stale SQLite eligibility workspace")
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod record_tests;
