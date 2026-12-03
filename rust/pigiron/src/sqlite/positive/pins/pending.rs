//! Offline selection of one actual pending Resume reaction.

use std::num::NonZeroU128;

use pigiron_promise_codec::{decode_reaction, reaction_key};
use pigiron_promise_jobs::{
    CompartmentId, ContinuationId, PromiseId, PromiseState, ReactionAction, ResolverGate,
};

use crate::{
    sqlite::{inventory::CommittedRead, Head, SqliteStore},
    store::Space,
};

use super::{
    corrupt, point, reaction_prefix, reaction_prefix_upper, reaction_range_exists, read_pin_state,
    required_point, with_pin_read, Meter, StepResult,
};

// Two branches. Each can contain its home, action tag, handler tag and
// identity, and result capability identity.
const MAX_REACTION_BYTES: usize = 2 * (8 + 1 + 1 + 8 + 8);

/// Local evidence from the selected pin and reaction at the expected head.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PendingResumeInspection {
    MissingPin,
    Unsupported,
    Selected {
        promise: PromiseId,
        continuation: ContinuationId,
        home: CompartmentId,
    },
}

impl SqliteStore {
    /// Inspect slot zero of a pinned Promise with one pending reaction and an
    /// Open resolver gate, under the exact committed head and host enrollment.
    ///
    /// Selection verifies the pin and the two recorded Resume branches.
    /// It does not verify a frame or Code, convey invocation authority, or
    /// update any positive graph, scratch workspace, or source record.
    pub fn inspect_pinned_pending_resume(
        &self,
        expected: &Head,
        enrollment: [u8; 32],
        serial: NonZeroU128,
        meter: &mut Meter,
    ) -> StepResult<PendingResumeInspection> {
        with_pin_read(self, expected, enrollment, meter, |read, issued| {
            let Some(pin) = read_pin_state(read, serial, issued)? else {
                return Ok(PendingResumeInspection::MissingPin);
            };
            if pin.gate != ResolverGate::Open || pin.state != (PromiseState::Pending { count: 1 }) {
                return Ok(PendingResumeInspection::Unsupported);
            }
            inspect_reaction(read, pin.support.promise, pin.scheduler_floor)
        })
    }
}

fn inspect_reaction(
    read: &mut CommittedRead<'_>,
    promise: PromiseId,
    scheduler_floor: u64,
) -> StepResult<PendingResumeInspection> {
    let key = reaction_key(promise, 0);
    let prefix = reaction_prefix(&key);
    let (upper, len) = reaction_prefix_upper(prefix);
    if reaction_range_exists(read, prefix, &key, true)?
        || reaction_range_exists(read, &key, &upper[..len], false)?
    {
        return Err(corrupt("unexpected key in the selected Promise reaction range").into());
    }

    let data = required_point(read, point(Space::Execution, key), MAX_REACTION_BYTES)?;
    let reaction =
        decode_reaction(&data).map_err(|_| corrupt("malformed selected Promise reaction"))?;
    let fulfilled = reaction.on_fulfilled;
    let rejected = reaction.on_rejected;
    let issued = |id| id != 0 && id <= scheduler_floor;
    match (fulfilled.action, rejected.action) {
        (ReactionAction::Resume(continuation), ReactionAction::Resume(_))
            if fulfilled == rejected && issued(continuation.0) =>
        {
            Ok(PendingResumeInspection::Selected {
                promise,
                continuation,
                home: fulfilled.compartment,
            })
        }
        (
            ReactionAction::Then {
                handler: on_fulfilled,
                result,
            },
            ReactionAction::Then {
                handler: on_rejected,
                result: rejected_result,
            },
        ) if result == rejected_result
            && issued(result.0)
            && [on_fulfilled, on_rejected]
                .into_iter()
                .flatten()
                .all(|handler| issued(handler.0)) =>
        {
            Ok(PendingResumeInspection::Unsupported)
        }
        _ => Err(corrupt("inconsistent selected Promise reaction branches").into()),
    }
}
