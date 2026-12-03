//! Read-only proof of a selected, independently enrolled consumer pin.
//!
//! Beyond committed-head admission, the zero-reaction verifier needs at most 42
//! operations and 2,142 logical bytes. There are 16 typed point reads and
//! decodes (keys at most 38 bytes and 165 total body bytes), eight exact
//! absence probes, one reaction range seek and the eight-byte layout check.

use std::num::NonZeroU128;

use pigiron_consumer_pin_codec::{
    decode_issued, decode_lineage, decode_pin, pin_key, PinRecord, ResolverKind as PinKind,
    ISSUED_KEY, LINEAGE_KEY,
};
use pigiron_promise_codec::{
    decode_promise_state, decode_resolver_gate, promise_state_key, reaction_key, resolver_gate_key,
    ResolverGateId,
};
use pigiron_promise_jobs::{Completion, PromiseId, PromiseState, ResolverGate};
use rusqlite::params;

use crate::{
    compiler::ScriptProfile,
    heap::{
        compartment_key, object_key,
        promise::{
            allocation_key, intrinsic_resolver_exclusions, pin_header_matches, resolver_key,
            ResolverKind, ResolverSlots, MAX_PROMISE_REACTIONS,
        },
        ObjectId, ObjectKind,
    },
    sqlite::{
        inventory::CommittedRead, Head, InventoryPointProgress, Layout, SqliteStore,
        PACKED_SET_LAYOUT,
    },
    store::{
        incompatible_format, problem, PointKey, Space, StoreError, StoreErrorKind,
        BIGINT_COMPARISONS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    },
    vm::global_identity_key,
};

use super::{Meter, StepError, StepResult};

mod pending;
pub use pending::PendingResumeInspection;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct PinSupport {
    pub serial: NonZeroU128,
    pub resolver: ObjectId,
    pub promise: PromiseId,
    pub gate: ResolverGateId,
    pub origin: ObjectId,
    pub home: ObjectId,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum PinCoverageGap {
    PendingReactions,
    SettledPromise,
    UsedGate,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum PinOutcome {
    Verified(PinSupport),
    Missing,
    Blocker(PinCoverageGap),
}

fn corrupt(message: &'static str) -> StoreError {
    problem(StoreErrorKind::Corrupt, message)
}

/// Verify a canonical serial without accepting or returning an invocation token.
///
/// A native read holds the exact head and authoritative proofs for all selected
/// points. Nothing derived from the pin's secret enters the outcome.
pub(super) fn verify(
    source: &SqliteStore,
    head: &Head,
    enrollment: [u8; 32],
    serial: NonZeroU128,
    meter: &mut Meter,
) -> StepResult<PinOutcome> {
    with_pin_read(source, head, enrollment, meter, |read, issued| {
        verify_in_snapshot(read, serial, issued)
    })
}

/// Authenticate the protected enrollment and issuance under one exact head.
pub(super) fn prove_enrollment(
    source: &SqliteStore,
    head: &Head,
    enrollment: [u8; 32],
    meter: &mut Meter,
) -> StepResult<()> {
    with_pin_read(source, head, enrollment, meter, |_, _| Ok(()))
}

fn with_pin_read<T>(
    source: &SqliteStore,
    head: &Head,
    enrollment: [u8; 32],
    meter: &mut Meter,
    action: impl FnOnce(&mut CommittedRead<'_>, u128) -> StepResult<T>,
) -> StepResult<T> {
    meter.debit(0, 0)?;
    if head.format_version != BIGINT_COMPARISONS_CONSUMER_MESSAGE_DELIVERY_FORMAT
        || !matches!(source.layout, Layout::PackedSet)
    {
        return Err(incompatible_format().into());
    }
    let (progress, work) = source.with_committed_read(head, meter.remaining(), |read| {
        Ok(read_enrollment(read, enrollment).and_then(|issued| action(read, issued)))
    });
    meter.absorb(work)?;
    progress?.ok_or(StepError::Deferred)?
}

fn read_enrollment(read: &mut CommittedRead<'_>, enrollment: [u8; 32]) -> StepResult<u128> {
    reserve_probe(read, 8)?;
    let layout: i64 = read
        .meter
        .query(read.connection, "PRAGMA user_version", |statement| {
            statement.query_row([], |row| row.get(0))
        })?;
    if layout != PACKED_SET_LAYOUT {
        return Err(problem(StoreErrorKind::Stale, "consumer pin source layout changed").into());
    }

    let lineage = required_point(read, point(Space::Root, LINEAGE_KEY), 33)?;
    let lineage =
        decode_lineage(&lineage).ok_or_else(|| corrupt("malformed consumer enrollment"))?;
    let issued = required_point(read, point(Space::Root, ISSUED_KEY), 17)?;
    let issued = decode_issued(&issued).ok_or_else(|| corrupt("malformed consumer issuance"))?;
    if lineage != enrollment {
        return Err(problem(
            StoreErrorKind::Conflict,
            "consumer enrollment differs from lineage",
        )
        .into());
    }

    Ok(issued)
}

fn verify_in_snapshot(
    read: &mut CommittedRead<'_>,
    serial: NonZeroU128,
    issued: u128,
) -> StepResult<PinOutcome> {
    let Some(pin) = read_pin_state(read, serial, issued)? else {
        return Ok(PinOutcome::Missing);
    };
    match pin.state {
        PromiseState::Pending { count: 0 } => {
            if reaction_exists(read, pin.support.promise)? {
                return Err(corrupt("reaction exists for zero-count consumer Promise").into());
            }
        }
        PromiseState::Pending { .. } => {
            return Ok(PinOutcome::Blocker(PinCoverageGap::PendingReactions));
        }
        PromiseState::Settled(_) => {
            return Ok(PinOutcome::Blocker(PinCoverageGap::SettledPromise));
        }
    }
    if pin.gate != ResolverGate::Open {
        return Ok(PinOutcome::Blocker(PinCoverageGap::UsedGate));
    }
    Ok(PinOutcome::Verified(pin.support))
}

struct PinState {
    support: PinSupport,
    state: PromiseState,
    gate: ResolverGate,
    scheduler_floor: u64,
}

fn read_pin_state(
    read: &mut CommittedRead<'_>,
    serial: NonZeroU128,
    issued: u128,
) -> StepResult<Option<PinState>> {
    let Some(record) = read_point(read, &point(Space::Root, pin_key(serial)), 42)? else {
        return Ok(None);
    };
    // Keep only public proof fields from the pin codec.
    let PinRecord {
        origin: origin_compartment,
        target,
        home: home_compartment,
        kind: pinned_kind,
        ..
    } = decode_pin(&record).ok_or_else(|| corrupt("malformed selected consumer pin"))?;
    drop(record);
    if serial.get() > issued {
        return Err(corrupt("selected consumer pin exceeds issuance").into());
    }
    let resolver = ObjectId::from(target);
    let origin = global(read, origin_compartment)?;
    let home = if home_compartment == origin_compartment {
        origin
    } else {
        global(read, home_compartment)?
    };
    require_header(read, resolver, ObjectKind::Function)?;
    let slots = ResolverSlots::decode(&required_point(read, resolver_key(resolver), 25)?)?;
    let kind = match slots.kind {
        ResolverKind::Resolve => PinKind::Resolve,
        ResolverKind::Reject => PinKind::Reject,
    };
    if slots.home.0 != home_compartment || kind != pinned_kind {
        return Err(corrupt("consumer pin disagrees with resolver home or kind").into());
    }
    for key in intrinsic_resolver_exclusions(resolver) {
        if record_exists(read, &key)? {
            return Err(corrupt("incompatible consumer resolver companion").into());
        }
    }

    let promise = ObjectId::read(&slots.promise.0.to_be_bytes())?;
    require_header(read, promise, ObjectKind::Promise)?;
    let state = required_point(
        read,
        point(Space::Execution, promise_state_key(slots.promise)),
        9,
    )?;
    let state =
        decode_promise_state(&state).map_err(|_| corrupt("malformed selected Promise state"))?;
    let gate = required_point(
        read,
        point(Space::Execution, resolver_gate_key(slots.gate)),
        1,
    )?;
    let gate =
        decode_resolver_gate(&gate).map_err(|_| corrupt("malformed selected resolver gate"))?;

    let object_floor = floor(read, point(Space::Allocation, b"object"))?;
    if [resolver, promise, origin, home]
        .iter()
        .any(|id| u64::from_be_bytes(id.to_bytes()) > object_floor)
    {
        return Err(corrupt("consumer pin object exceeds allocation frontier").into());
    }
    let scheduler_floor = floor(read, allocation_key())?;
    if slots.gate.0 > scheduler_floor {
        return Err(corrupt("consumer resolver gate exceeds scheduler frontier").into());
    }

    match state {
        PromiseState::Pending { count } => {
            if count > MAX_PROMISE_REACTIONS {
                return Err(corrupt("invalid selected Promise reaction count").into());
            }
        }
        PromiseState::Settled(Completion::Fulfill(value) | Completion::Reject(value)) => {
            if value.0 == 0 || value.0 > scheduler_floor {
                return Err(corrupt("settled Promise value exceeds scheduler frontier").into());
            }
        }
    }
    Ok(Some(PinState {
        support: PinSupport {
            serial,
            resolver,
            promise: slots.promise,
            gate: slots.gate,
            origin,
            home,
        },
        state,
        gate,
        scheduler_floor,
    }))
}

fn point(space: Space, key: impl AsRef<[u8]>) -> PointKey {
    PointKey {
        space,
        key: key.as_ref().to_vec(),
    }
}

fn reserve_probe(read: &mut CommittedRead<'_>, bytes: u64) -> StepResult<()> {
    if read.reserve(1, bytes) {
        Ok(())
    } else {
        Err(StepError::Deferred)
    }
}

fn read_point(
    read: &mut CommittedRead<'_>,
    key: &PointKey,
    cap: usize,
) -> StepResult<Option<Vec<u8>>> {
    match read.read_point(key, Some(cap))? {
        InventoryPointProgress::Deferred => Err(StepError::Deferred),
        InventoryPointProgress::Missing => Ok(None),
        InventoryPointProgress::Point(record) => {
            reserve_probe(read, (1 + key.key.len() + record.len()) as u64)?;
            Ok(Some(record))
        }
    }
}

fn required_point(read: &mut CommittedRead<'_>, key: PointKey, cap: usize) -> StepResult<Vec<u8>> {
    read_point(read, &key, cap)?
        .ok_or_else(|| corrupt("missing selected consumer pin record").into())
}

fn global(read: &mut CommittedRead<'_>, compartment: u64) -> StepResult<ObjectId> {
    let id = ObjectId::read(&required_point(read, compartment_key(compartment), 8)?)?;
    require_header(read, id, ObjectKind::Ordinary)?;
    if required_point(read, global_identity_key(id), 1)? != [1] {
        return Err(corrupt("invalid selected consumer global brand").into());
    }
    Ok(id)
}

fn require_header(read: &mut CommittedRead<'_>, id: ObjectId, kind: ObjectKind) -> StepResult<()> {
    let record = required_point(read, object_key(id, 1), 1)?;
    if !pin_header_matches(&record, ScriptProfile::BigIntComparisons58, kind)? {
        return Err(corrupt("invalid consumer pin object brand").into());
    }
    Ok(())
}

fn floor(read: &mut CommittedRead<'_>, key: PointKey) -> StepResult<u64> {
    let bytes = required_point(read, key, 8)?;
    let bytes = bytes
        .try_into()
        .map_err(|_| corrupt("malformed allocation frontier"))?;
    Ok(u64::from_be_bytes(bytes))
}

fn record_exists(read: &mut CommittedRead<'_>, key: &PointKey) -> StepResult<bool> {
    // All selected keys use the ordinary record route on layout 3.
    reserve_probe(read, 10 + key.key.len() as u64)?;
    Ok(read.meter.query(
        read.connection,
        "SELECT EXISTS(SELECT 1 FROM pigiron_record WHERE space = ?1 AND key = ?2)",
        |statement| statement.query_row(params![key.space as u8, key.key], |row| row.get(0)),
    )?)
}

fn reaction_exists(read: &mut CommittedRead<'_>, promise: PromiseId) -> StepResult<bool> {
    let key = reaction_key(promise, 0);
    let prefix = reaction_prefix(&key);
    let (upper, len) = reaction_prefix_upper(prefix);
    reaction_range_exists(read, prefix, &upper[..len], true)
}

fn reaction_range_exists(
    read: &mut CommittedRead<'_>,
    lower: &[u8],
    upper: &[u8],
    include_lower: bool,
) -> StepResult<bool> {
    const INCLUSIVE: &str = "SELECT EXISTS(SELECT 1 FROM pigiron_record
        WHERE space = ?1 AND key >= ?2 AND key < ?3 LIMIT 1)";
    const EXCLUSIVE: &str = "SELECT EXISTS(SELECT 1 FROM pigiron_record
        WHERE space = ?1 AND key > ?2 AND key < ?3 LIMIT 1)";
    reserve_probe(read, 10 + (lower.len() + upper.len()) as u64)?;
    Ok(read.meter.query(
        read.connection,
        if include_lower { INCLUSIVE } else { EXCLUSIVE },
        |statement| {
            statement.query_row(params![Space::Execution as u8, lower, upper], |row| {
                row.get(0)
            })
        },
    )?)
}

fn reaction_prefix(key: &[u8; 25]) -> &[u8; 17] {
    key[..17].try_into().expect("fixed Promise reaction prefix")
}

fn reaction_prefix_upper(prefix: &[u8; 17]) -> ([u8; 17], usize) {
    let mut upper = *prefix;
    let last = prefix
        .iter()
        .rposition(|&byte| byte < 255)
        .expect("ASCII reaction prefix");
    upper[last] += 1;
    (upper, last + 1)
}

#[cfg(test)]
mod tests;
