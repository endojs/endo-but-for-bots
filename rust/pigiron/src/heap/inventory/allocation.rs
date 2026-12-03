//! Check the independent format 16 Promise scheduler issuance floor.

use pigiron_promise_jobs::{Completion, PromiseState};

use crate::heap::{
    for_in::ForInOwner,
    promise::{nonzero_word, SCRIPT_PREFIX},
    spread::{SpreadHeader, SpreadOwner},
};

use super::{
    async_slots::Companion, enumerations, FrameRecord, InventoryPoint, PointDetails, PointEdge,
    PointRole, StoreError,
};

pub(super) fn script_identity(key: &[u8]) -> Result<Option<u64>, StoreError> {
    key.strip_prefix(SCRIPT_PREFIX)
        .map(nonzero_word)
        .transpose()
}

pub(super) fn check(points: &[InventoryPoint<'_>], unresolved: &mut [bool]) {
    let floor = points
        .iter()
        .position(|(_, role, _)| matches!(role, PointRole::PromiseAllocationFloor(_)));
    let last_issued = floor.map_or(0, |index| {
        let PointRole::PromiseAllocationFloor(last_issued) = points[index].1 else {
            unreachable!("selected point has a Promise allocation floor role");
        };
        last_issued
    });
    let mut out_of_range = false;
    for ((_, role, details), unresolved) in points.iter().zip(unresolved.iter_mut()) {
        if greatest_claim(role, details).is_some_and(|id| id > last_issued) {
            *unresolved = true;
            out_of_range = true;
        }
    }
    if let Some(index) = floor {
        unresolved[index] |= out_of_range;
    }
}

fn greatest_claim(role: &PointRole, details: &PointDetails<'_>) -> Option<u64> {
    let (identity, edges) = match role {
        PointRole::PromiseCapability { id, edges } => (Some(id.0), edges.as_slice()),
        PointRole::PromiseValue { id, edges } => (Some(id.0), edges.as_slice()),
        PointRole::ResolverGate(id) => (Some(id.0), &[][..]),
        PointRole::PromiseState {
            state: PromiseState::Settled(Completion::Fulfill(id) | Completion::Reject(id)),
            ..
        } => (Some(id.0), &[][..]),
        PointRole::ResolverSlots { edges, .. }
        | PointRole::PromiseFinallyCapture { edges, .. }
        | PointRole::PendingReaction { edges, .. }
        | PointRole::AsyncFrameHeader(edges) => (None, edges.as_slice()),
        _ => (None, &[][..]),
    };
    let frame = match &details.frame {
        Some(FrameRecord::Header { frame, .. }) => Some(frame.0),
        Some(FrameRecord::Slot(slot)) => Some(slot.frame.0),
        None => None,
    };
    let companion = match details.frame_companion {
        Some(Companion::LiteralOwner(_, owner)) => Some(owner.frame.0),
        Some(Companion::Builder(
            _,
            SpreadHeader {
                owner: SpreadOwner::Suspended { frame, .. },
                ..
            },
        )) => Some(frame),
        _ => None,
    };
    let enumeration = match details.enumeration {
        Some(enumerations::Record::Cursor(_, ForInOwner::Suspended(frame, _))) => Some(frame.0),
        _ => None,
    };
    identity
        .into_iter()
        .chain(edges.iter().filter_map(edge_identity))
        .chain(details.async_root.map(|frame| frame.0))
        .chain(details.script_identity)
        .chain(frame)
        .chain(companion)
        .chain(enumeration)
        .max()
}

fn edge_identity(edge: &PointEdge) -> Option<u64> {
    match edge {
        PointEdge::Capability(id) => Some(id.0),
        PointEdge::ResolverGate(id) => Some(id.0),
        PointEdge::PromiseValue(id) => Some(id.0),
        PointEdge::PromiseCallable(id) => Some(id.0),
        PointEdge::ResumeFrame(id) => Some(id.0),
        PointEdge::Object(_)
        | PointEdge::Endowment { .. }
        | PointEdge::Intrinsic(_)
        | PointEdge::WellKnownSymbol(_)
        | PointEdge::AsyncFrame(_)
        | PointEdge::Artifact(_)
        | PointEdge::Compartment(_)
        | PointEdge::Promise(_)
        | PointEdge::PendingReaction { .. } => None,
    }
}
