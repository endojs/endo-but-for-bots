//! Advancing logical I/O grants for one post-mark collection step.

use super::{corrupt, Audit, StoreError};
use crate::{
    heap::finalization_cells::{
        MAX_ACTIVE_CELL_BYTES, MAX_TARGET_BYTES, MAX_TOKEN_INDEX_KEY_BYTES,
    },
    store::finalization_inventory::{directory_budget, Budget},
};

// Frame and held addresses are tag + owner + ordinal.
const CELL_KEY_BYTES: u64 = 1 + 8 + 8;
const MAX_BATCH: u64 = 5;
const ADDRESS_FRAME: u64 = 1 + 8;
const EDIT_FRAME: u64 = ADDRESS_FRAME + 1 + 8;

// A newly cleared frame can keep a maximal token. A rewritten active
// frame drops its token. A token-index deletion has the largest key.
// Weak invalidations delete keys with one weak suffix and no body.
const MAX_EDIT_PAYLOAD: u64 = CELL_KEY_BYTES + 1 + 8 + 1 + MAX_TARGET_BYTES as u64 + 4;
const MAX_EDIT_BYTES: u64 = EDIT_FRAME + MAX_EDIT_PAYLOAD;

pub(super) fn lookup(max_key: u64) -> Result<Budget, StoreError> {
    // A hit rereads a source successor. SQLite can inspect other partition
    // heads on that read, and the directory locator includes a predecessor.
    // Both can have wider keys than the selected 17-byte registration key.
    directory_budget(max_key.max(CELL_KEY_BYTES), MAX_ACTIVE_CELL_BYTES as u64).ok_or_else(overflow)
}

fn overflow() -> StoreError {
    corrupt("collection I/O grant overflow")
}

fn plus(left: Budget, right: Budget) -> Result<Budget, StoreError> {
    Ok(Budget {
        record_operations: left
            .record_operations
            .checked_add(right.record_operations)
            .ok_or_else(overflow)?,
        logical_bytes: left
            .logical_bytes
            .checked_add(right.logical_bytes)
            .ok_or_else(overflow)?,
    })
}

fn relationship(width: u64, max_key: u64) -> Result<Budget, StoreError> {
    let read = lookup(max_key)?;
    // Resolving a name and testing its mark are two probes. Active
    // transitions can test target and token, and cleared transitions can
    // test owner and token. Match the projection's witness allowance.
    let membership = Budget {
        record_operations: 2,
        logical_bytes: width.checked_add(64).ok_or_else(overflow)?,
    };
    // The local cell join reads the registration group, registry owner and
    // allocation floor. Their fixed-size coordinates, widths and ordinals
    // fit in 128 bytes, plus the typed names for callback, held, target and
    // token. The reread and transition each validate one bounded frame.
    let validation = Budget {
        record_operations: 3 + 2,
        logical_bytes: width
            .checked_mul(4)
            .and_then(|names| names.checked_add(128 + 2 * MAX_ACTIVE_CELL_BYTES as u64))
            .ok_or_else(overflow)?,
    };
    let batch = Budget {
        record_operations: MAX_BATCH,
        logical_bytes: MAX_BATCH * MAX_EDIT_BYTES,
    };
    let reads = plus(read, read)?;
    let memberships = plus(membership, membership)?;
    plus(plus(reads, memberships)?, plus(validation, batch)?)
}

pub(super) fn discovery(audit: &Audit, width: u64, max_key: u64) -> Result<Budget, StoreError> {
    // Guard the largest expression in Audit::charge before calling it.
    width
        .checked_mul(2)
        .and_then(|names| names.checked_add((32 + 17 * 2) + 17 + (9 + 32 * 2)))
        .ok_or_else(overflow)?;
    plus(audit.charge(width), relationship(width, max_key)?)
}

pub(super) fn pending(width: u64, max_key: u64) -> Result<Budget, StoreError> {
    // The prior eligibility probe carries a previous order and returns
    // a cell with an owner and an order. Each order is two ordinals.
    let eligibility = Budget {
        record_operations: 1,
        logical_bytes: 1 + 16 + 8 + 16,
    };
    plus(eligibility, relationship(width, max_key)?)
}

pub(super) fn order() -> Budget {
    // One ordered read carries the previous key and returns up to one edit.
    Budget {
        record_operations: 1,
        logical_bytes: ADDRESS_FRAME + MAX_TOKEN_INDEX_KEY_BYTES as u64 + MAX_EDIT_BYTES,
    }
}

pub(super) fn clock() -> Budget {
    Budget {
        record_operations: 1,
        logical_bytes: EDIT_FRAME + b"finalization-collection".len() as u64 + 8,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookup_covers_wide_inventory_keys() {
        let narrow = lookup(CELL_KEY_BYTES).unwrap();
        let wide = lookup(4096).unwrap();
        assert_eq!(narrow.record_operations, wide.record_operations);
        assert!(wide.logical_bytes > narrow.logical_bytes);
    }

    #[test]
    fn grants_check_source_and_total_widths() {
        assert!(lookup(u64::MAX).is_err());
        assert!(discovery(&Audit::default(), u64::MAX, CELL_KEY_BYTES).is_err());
        assert!(pending(u64::MAX, CELL_KEY_BYTES).is_err());
        // This key bound fits one directory grant and overflows two grants.
        let max_key = u64::MAX / 32;
        assert!(lookup(max_key).is_ok());
        assert!(discovery(&Audit::default(), 64, max_key).is_err());
        assert!(pending(64, max_key).is_err());
    }
}
