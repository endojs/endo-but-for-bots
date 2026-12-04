//! Disposable, file-backed target index. Only the projection owns its connection.

use rusqlite::{params, Connection, OptionalExtension};

use super::{ActiveRegistration, FinalizationTarget, MAX_TARGET_BYTES};
use crate::{
    heap::finalization_cells::decode_cell_id,
    heap::ObjectId,
    sqlite::database_error,
    store::{problem, StoreError, StoreErrorKind},
};

const FIRST: &str = "SELECT address FROM incidence WHERE target=?1 ORDER BY address LIMIT 1";
const RESUME: &str =
    "SELECT address FROM incidence WHERE target=?1 AND address>?2 ORDER BY address LIMIT 1";

fn address(row: ActiveRegistration) -> [u8; 16] {
    let mut bytes = [0; 16];
    bytes[..8].copy_from_slice(&row.owner.to_bytes());
    bytes[8..].copy_from_slice(&row.cell.get().to_be_bytes());
    bytes
}

fn decode(bytes: [u8; 16]) -> Result<ActiveRegistration, StoreError> {
    Ok(ActiveRegistration {
        owner: ObjectId::read(&bytes[..8])?,
        cell: decode_cell_id(&bytes[8..])?,
    })
}

pub(super) struct Scratch {
    connection: Connection,
    lost: bool,
}

impl Scratch {
    pub(super) fn new() -> Result<Self, StoreError> {
        // SQLite can evict temporary database pages and removes the private
        // file on close. A lost source or discarded workspace must be rebuilt.
        let connection = Connection::open("").map_err(database_error)?;
        connection
            .execute_batch(&format!(
                "CREATE TABLE incidence (
                target BLOB NOT NULL CHECK (length(target) BETWEEN 3 AND {MAX_TARGET_BYTES}),
                address BLOB NOT NULL CHECK (length(address)=16),
                PRIMARY KEY(target,address)
             ) STRICT, WITHOUT ROWID;
             CREATE TABLE progress (
                id INTEGER PRIMARY KEY CHECK (id=1),
                cursor BLOB NOT NULL CHECK (length(cursor) IN (0,16)),
                complete INTEGER NOT NULL CHECK (complete IN (0,1))
             ) STRICT;
             INSERT INTO progress VALUES(1,X'',0);"
            ))
            .map_err(database_error)?;
        Ok(Self {
            connection,
            lost: false,
        })
    }

    pub(super) fn available(&self) -> Result<(), StoreError> {
        if self.lost {
            return Err(problem(
                StoreErrorKind::Stale,
                "lost finalization projection transaction",
            ));
        }
        Ok(())
    }

    pub(super) fn advance(
        &mut self,
        after: Option<ActiveRegistration>,
        row: Option<(&FinalizationTarget, ActiveRegistration)>,
    ) -> Result<(), StoreError> {
        self.available()?;
        let before = after.map(address);
        let before = before.as_ref().map_or(&[][..], |bytes| bytes.as_slice());
        let transaction = self.connection.transaction().map_err(database_error)?;
        let result = (|| {
            let next = row.map(|(_, row)| address(row));
            if let (Some((target, _)), Some(address)) = (row, next.as_ref()) {
                transaction
                    .prepare_cached("INSERT INTO incidence VALUES(?1,?2)")
                    .map_err(database_error)?
                    .execute(params![&target.0, address])
                    .map_err(database_error)?;
            }
            let count = transaction.prepare_cached(
                "UPDATE progress SET cursor=?1,complete=?2 WHERE id=1 AND cursor=?3 AND complete=0"
            ).map_err(database_error)?.execute(params![
                next.as_ref().map_or(before, |bytes| bytes.as_slice()), row.is_none(), before
            ]).map_err(database_error)?;
            if count != 1 {
                return Err(problem(
                    StoreErrorKind::Corrupt,
                    "finalization projection cursor mismatch",
                ));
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

    pub(super) fn seek(
        &self,
        target: &FinalizationTarget,
        after: Option<ActiveRegistration>,
    ) -> Result<Option<ActiveRegistration>, StoreError> {
        self.available()?;
        let mut query = self
            .connection
            .prepare_cached(if after.is_some() { RESUME } else { FIRST })
            .map_err(database_error)?;
        let read = |row: &rusqlite::Row<'_>| row.get::<_, [u8; 16]>(0);
        let value = match after {
            Some(after) => query.query_row(params![&target.0, address(after)], read),
            None => query.query_row([&target.0], read),
        }
        .optional()
        .map_err(database_error)?;
        value.map(decode).transpose()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::num::NonZeroU64;
    use rusqlite::StatementStatus;

    fn row(owner: u64, cell: u64) -> ActiveRegistration {
        ActiveRegistration {
            owner: NonZeroU64::new(owner).unwrap().into(),
            cell: NonZeroU64::new(cell).unwrap(),
        }
    }

    #[test]
    fn cursor_and_incidence_commit_together() {
        let mut scratch = Scratch::new().unwrap();
        let target = FinalizationTarget::from_canonical(b"\x07\x11FinalizationRegistry").unwrap();
        let first = row(1, 3);
        let second = row(2, 1);
        scratch.advance(None, Some((&target, first))).unwrap();
        // Inject a stale expected position after the candidate row has been
        // inserted. The unsuccessful cursor update must roll back that row.
        assert_eq!(
            scratch
                .advance(None, Some((&target, second)))
                .unwrap_err()
                .kind,
            StoreErrorKind::Corrupt
        );
        assert_eq!(scratch.seek(&target, Some(first)).unwrap(), None);
        scratch
            .advance(Some(first), Some((&target, second)))
            .unwrap();
        scratch.advance(Some(second), None).unwrap();
        assert_eq!(scratch.seek(&target, Some(first)).unwrap(), Some(second));
        let late = row(u64::MAX, u64::MAX);
        assert!(scratch
            .advance(Some(second), Some((&target, late)))
            .is_err());
        assert_eq!(scratch.seek(&target, Some(second)).unwrap(), None);
    }

    // Inspect the production prepared statement on the same private connection.
    fn measured(
        scratch: &Scratch,
        target: &FinalizationTarget,
        after: Option<ActiveRegistration>,
        expected: Option<ActiveRegistration>,
    ) -> i32 {
        let sql = if after.is_some() { RESUME } else { FIRST };
        {
            let stmt = scratch.connection.prepare_cached(sql).unwrap();
            stmt.reset_status(StatementStatus::VmStep);
            stmt.reset_status(StatementStatus::FullscanStep);
            stmt.reset_status(StatementStatus::Sort);
        }
        assert_eq!(scratch.seek(target, after).unwrap(), expected);
        let stmt = scratch.connection.prepare_cached(sql).unwrap();
        assert_eq!(stmt.get_status(StatementStatus::FullscanStep), 0);
        assert_eq!(stmt.get_status(StatementStatus::Sort), 0);
        let steps = stmt.get_status(StatementStatus::VmStep);
        assert!(steps > 0);
        steps
    }

    #[test]
    fn late_target_seek_scales_with_selected_rows() {
        let target = FinalizationTarget::from_canonical(b"\x07\x11FinalizationRegistry").unwrap();
        let first = row(1, u64::MAX);
        let second = row(u64::MAX, 1);
        let mut small = None;
        for count in [1_024, 1_000_000] {
            let mut scratch = Scratch::new().unwrap();
            // Bulk seed the private physical index outside the measured query.
            let inserted = scratch
                .connection
                .execute(
                    "WITH RECURSIVE seed(n) AS (
                    VALUES(1) UNION ALL SELECT n+1 FROM seed WHERE n<?1)
                 INSERT INTO incidence SELECT X'060000000000000002',
                    unhex('0000000000000002'||printf('%016x',n)) FROM seed",
                    [count],
                )
                .unwrap();
            assert_eq!(inserted, count as usize);
            scratch.advance(None, Some((&target, first))).unwrap();
            scratch
                .advance(Some(first), Some((&target, second)))
                .unwrap();
            scratch.advance(Some(second), None).unwrap();
            let work = [
                measured(&scratch, &target, None, Some(first)),
                measured(&scratch, &target, Some(first), Some(second)),
                measured(&scratch, &target, Some(second), None),
            ];
            assert_eq!(*small.get_or_insert(work), work);
            let mut control = scratch
                .connection
                .prepare(
                    "SELECT address FROM incidence WHERE substr(target,1)=?1 AND address>?2
                 ORDER BY target,address LIMIT 1",
                )
                .unwrap();
            let result: [u8; 16] = control
                .query_row(params![&target.0, address(first)], |record| record.get(0))
                .unwrap();
            assert_eq!(result, address(second));
            let scan = control.get_status(StatementStatus::VmStep);
            assert!(scan > count);
            println!("finalization target index: {count} unrelated; first/resumed/end {work:?}; scan {scan}");
        }
    }
}
