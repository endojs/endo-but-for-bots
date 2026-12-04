//! Verified diagnostic reads from the writer's merged registration image.

use std::rc::Rc;

use crate::store::finalization_projection::{
    ActiveRegistration, FinalizationProjection, FinalizationTarget, VerifiedActiveRegistrations,
};

use super::*;

/// A read-only source bound to one borrow of a quiescent writer transaction.
/// Its image includes writes from finished deliveries in the group.
pub struct SqliteStagedFinalizationSource<'group> {
    store: &'group SqliteStore,
    connection: &'group Connection,
    identity: Rc<()>,
}

impl SqliteGroup<'_> {
    /// Verify the complete registration partition on the existing writer view.
    /// The borrow scopes the verified view and prevents writes while it is in
    /// use. This diagnostic does not establish reachability or authorize cleanup.
    pub fn verify_finalization_projection_source(
        &self,
    ) -> Result<SqliteStagedFinalizationSource<'_>, StoreError> {
        self.check_finalization_view()?;
        if self.delivery.is_some() {
            return Err(problem(
                StoreErrorKind::Stale,
                "finalization writer view has an active delivery",
            ));
        }
        let connection = self
            .connection
            .as_ref()
            .filter(|connection| !connection.is_autocommit())
            .ok_or_else(stale_writer)?;
        self.store.verify_finalization_image_in_view(connection)?;
        Ok(SqliteStagedFinalizationSource {
            store: self.store,
            connection,
            identity: Rc::new(()),
        })
    }
}

fn stale_writer() -> StoreError {
    problem(
        StoreErrorKind::Stale,
        "finalization writer transaction is closed",
    )
}

impl VerifiedActiveRegistrations for SqliteStagedFinalizationSource<'_> {
    fn allocate_projection(&self) -> Result<FinalizationProjection, StoreError> {
        FinalizationProjection::new_sqlite(self)
    }

    fn identity(&self) -> &Rc<()> {
        &self.identity
    }

    fn check_current(&self) -> Result<(), StoreError> {
        if self.connection.is_autocommit() {
            return Err(stale_writer());
        }
        Ok(())
    }

    fn next_registration(
        &self,
        after: Option<ActiveRegistration>,
    ) -> Result<Option<(FinalizationTarget, ActiveRegistration)>, StoreError> {
        self.store.next_registration(self.connection, after)
    }
}

#[cfg(test)]
use crate::store::finalization_projection::{
    FinalizationProjectionSource, ProjectionProgress, TargetProgress,
};

#[cfg(test)]
mod tests;
