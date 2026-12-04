//! Exact-key records for async generator activations and requests.

#[cfg(feature = "checkpoint-transfer")]
mod drain_transfer;
#[cfg(feature = "checkpoint-transfer")]
mod transfer;
#[cfg(feature = "checkpoint-transfer")]
pub(crate) use transfer::validate_transfer;

use pigiron_promise_jobs::{CallableId, CapabilityId, CompartmentId, ContinuationId, PromiseId};

use crate::{
    compiler::{AsyncGeneratorMode, ScriptProfile},
    store::{Change, PointKey, Space, StoreError},
};

use super::{
    async_from_sync::{Owner, INTERNAL_CALLABLE_BIT},
    continuation::{FrameLayout, GeneratorHeader, ResumeOwner},
    corrupt, decode_value_for_profile, encode_value, u64_record, ObjectId, Value,
};

pub(crate) const OBJECT_TAG: u8 = 0x1f;
pub(crate) const HANDLER_TAG: u8 = 0x20;
pub(crate) const MAX_REQUESTS: u64 = 1024;

pub(crate) fn delegated(mode: AsyncGeneratorMode) -> bool {
    use AsyncGeneratorMode as Mode;

    matches!(
        mode,
        Mode::DelegatedNext
            | Mode::DelegatedThrow
            | Mode::DelegatedReturn
            | Mode::DelegatedRequest
            | Mode::DelegatedUnwrap
    )
}

pub(crate) fn key(table: &[u8], id: u64, slot: &[u8]) -> PointKey {
    PointKey {
        space: Space::Execution,
        key: [
            b"script-async-generator".as_slice(),
            table,
            &id.to_be_bytes(),
            slot,
        ]
        .concat(),
    }
}

pub(crate) fn object_word(object: ObjectId) -> u64 {
    u64::from_be_bytes(object.to_bytes())
}

fn nonzero(bytes: &[u8]) -> Result<u64, StoreError> {
    let id = u64_record(bytes)?;
    if id == 0 {
        return Err(corrupt("zero async generator record identity"));
    }
    Ok(id)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum State {
    SuspendedStart,
    SuspendedYield,
    Executing,
    DrainingQueue,
    Completed,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Header {
    pub state: State,
    pub home: CompartmentId,
    pub activation: ContinuationId,
    pub head: u64,
    pub tail: u64,
    pub drain: u64,
}

impl Header {
    pub(crate) fn decode(bytes: &[u8]) -> Result<Self, StoreError> {
        if bytes.len() != 41 {
            return Err(corrupt("invalid async generator header width"));
        }
        let state = match bytes[0] {
            0 => State::SuspendedStart,
            1 => State::SuspendedYield,
            2 => State::Executing,
            3 => State::DrainingQueue,
            4 => State::Completed,
            _ => return Err(corrupt("invalid async generator state")),
        };
        let header = Self {
            state,
            home: CompartmentId(u64_record(&bytes[1..9])?),
            activation: ContinuationId(u64_record(&bytes[9..17])?),
            head: nonzero(&bytes[17..25])?,
            tail: nonzero(&bytes[25..33])?,
            drain: u64_record(&bytes[33..41])?,
        };
        if header
            .tail
            .checked_sub(header.head)
            .is_none_or(|len| len > MAX_REQUESTS)
        {
            return Err(corrupt("invalid async generator queue bounds"));
        }
        Ok(header)
    }

    pub(crate) fn validate_committed(self) -> Result<(), StoreError> {
        let has_requests = self.head != self.tail;
        let valid = match self.state {
            State::SuspendedStart => {
                self.activation.0 != 0 && self.drain == 0 && !has_requests && self.head == 1
            }
            State::SuspendedYield => {
                self.activation.0 != 0 && self.drain == 0 && !has_requests && self.head > 1
            }
            State::Executing => self.activation.0 != 0 && self.drain == 0 && has_requests,
            State::DrainingQueue => self.activation.0 == 0 && self.drain != 0 && has_requests,
            State::Completed => self.activation.0 == 0 && self.drain == 0 && !has_requests,
        };
        if !valid {
            return Err(corrupt("invalid async generator owner shape"));
        }
        Ok(())
    }

    pub(crate) fn change(self, generator: ObjectId) -> Change {
        Change::Put(
            key(b"/", object_word(generator), &[]),
            [
                &[self.state as u8],
                self.home.0.to_be_bytes().as_slice(),
                &self.activation.0.to_be_bytes(),
                &self.head.to_be_bytes(),
                &self.tail.to_be_bytes(),
                &self.drain.to_be_bytes(),
            ]
            .concat(),
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Kind {
    Normal,
    Return,
    Throw,
}

pub(crate) struct Request {
    pub kind: Kind,
    pub capability: CapabilityId,
    pub value: Value,
}

impl Request {
    pub(crate) fn decode(bytes: &[u8], profile: ScriptProfile) -> Result<Self, StoreError> {
        if !(10..=9 + super::promise::MAX_VALUE_BYTES).contains(&bytes.len()) {
            return Err(corrupt("invalid async generator request width"));
        }
        let kind = match bytes[0] {
            0 => Kind::Normal,
            1 => Kind::Return,
            2 => Kind::Throw,
            _ => return Err(corrupt("invalid async generator request kind")),
        };
        let capability = CapabilityId(nonzero(&bytes[1..9])?);
        let value = decode_value_for_profile(&bytes[9..], profile)?;
        if encode_value(&value) != bytes[9..] {
            return Err(corrupt("noncanonical async generator request value"));
        }
        Ok(Self {
            kind,
            capability,
            value,
        })
    }

    pub(crate) fn changes(&self, generator: ObjectId, ordinal: u64) -> [Change; 2] {
        [
            Change::Put(
                key(b"-request/", object_word(generator), &ordinal.to_be_bytes()),
                [
                    &[self.kind as u8],
                    self.capability.0.to_be_bytes().as_slice(),
                    &encode_value(&self.value),
                ]
                .concat(),
            ),
            Change::Put(
                key(b"-capability/", self.capability.0, &[]),
                [generator.to_bytes(), ordinal.to_be_bytes()].concat(),
            ),
        ]
    }

    pub(crate) fn deletions(&self, generator: ObjectId, ordinal: u64) -> [Change; 2] {
        [
            Change::Delete(key(
                b"-request/",
                object_word(generator),
                &ordinal.to_be_bytes(),
            )),
            Change::Delete(key(b"-capability/", self.capability.0, &[])),
        ]
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct FrameHeader {
    pub generator: ObjectId,
    pub head: u64,
    pub mode: AsyncGeneratorMode,
    pub layout: GeneratorHeader,
}

impl FrameHeader {
    pub(crate) fn decode(bytes: &[u8]) -> Result<Self, StoreError> {
        if bytes.len() != 121 {
            return Err(corrupt("invalid async generator frame width"));
        }
        Ok(Self {
            generator: ObjectId::read(&bytes[..8])?,
            head: u64_record(&bytes[8..16])?,
            mode: AsyncGeneratorMode::try_from(bytes[16])
                .map_err(|()| corrupt("invalid async generator frame mode"))?,
            layout: GeneratorHeader::decode(&bytes[17..], true)?,
        })
    }

    pub(crate) fn matches_owner(self, generator: ObjectId, header: Header) -> bool {
        use AsyncGeneratorMode as Mode;

        let mode_ok = match header.state {
            State::Executing => {
                self.head == header.head
                    && !matches!(
                        self.mode,
                        Mode::Entry | Mode::PlainRequest | Mode::DelegatedRequest
                    )
            }
            State::SuspendedStart => self.head == 0 && self.mode == Mode::Entry,
            State::SuspendedYield => {
                self.head == 0 && matches!(self.mode, Mode::PlainRequest | Mode::DelegatedRequest)
            }
            _ => false,
        };
        self.generator == generator
            && self.layout.home == header.home
            && self.layout.offset & super::continuation::ASYNC_CLOSE_BIT == 0
            && mode_ok
    }

    pub(crate) fn matches_request(self, kind: Kind) -> bool {
        use AsyncGeneratorMode as Mode;

        match self.mode {
            Mode::PlainReturn
            | Mode::DelegatedUnwrap
            | Mode::DelegatedReturn
            | Mode::DelegatedAbsentReturn => kind == Kind::Return,
            Mode::DelegatedThrow | Mode::DelegatedMissingThrowClose => {
                matches!(kind, Kind::Return | Kind::Throw)
            }
            _ => true,
        }
    }

    pub(super) fn encode(
        generator: ObjectId,
        head: u64,
        mode: AsyncGeneratorMode,
        layout: FrameLayout,
    ) -> Vec<u8> {
        [
            generator.to_bytes().as_slice(),
            &head.to_be_bytes(),
            &[mode as u8],
            &GeneratorHeader::encode(layout),
        ]
        .concat()
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct AwaitOwner {
    pub awaited: PromiseId,
    pub owner: ResumeOwner,
}

impl AwaitOwner {
    pub(crate) fn decode(bytes: &[u8]) -> Result<Self, StoreError> {
        if bytes.len() != 17 {
            return Err(corrupt("invalid async generator Await owner width"));
        }
        let awaited = PromiseId(nonzero(&bytes[..8])?);
        let index = u64_record(&bytes[9..])?;
        let owner = match bytes[8] {
            0 if index < super::promise::MAX_PROMISE_REACTIONS => {
                ResumeOwner::PendingReaction(index)
            }
            1 => ResumeOwner::RunnableJob(index),
            _ => return Err(corrupt("invalid async generator Await owner")),
        };
        Ok(Self { awaited, owner })
    }

    pub(crate) fn change(self, activation: ContinuationId) -> Change {
        let (tag, index) = match self.owner {
            ResumeOwner::PendingReaction(index) => (0, index),
            ResumeOwner::RunnableJob(index) => (1, index),
        };
        Change::Put(
            key(b"-await-owner/", activation.0, &[]),
            [
                self.awaited.0.to_be_bytes().as_slice(),
                &[tag],
                &index.to_be_bytes(),
            ]
            .concat(),
        )
    }
}

fn encode_owner(owner: Owner) -> [u8; 17] {
    let (tag, source, index) = match owner {
        Owner::Reaction(source, index) => (0, source.0, index),
        Owner::Job(index) => (1, 0, index),
    };
    let mut bytes = [0; 17];
    bytes[0] = tag;
    bytes[1..9].copy_from_slice(&source.to_be_bytes());
    bytes[9..].copy_from_slice(&index.to_be_bytes());
    bytes
}

fn decode_owner(bytes: &[u8; 17]) -> Result<Owner, StoreError> {
    let source = u64_record(&bytes[1..9])?;
    let index = u64_record(&bytes[9..])?;
    match bytes[0] {
        0 if source != 0 && index < super::promise::MAX_PROMISE_REACTIONS => {
            Ok(Owner::Reaction(PromiseId(source), index))
        }
        1 if source == 0 => Ok(Owner::Job(index)),
        _ => Err(corrupt("invalid async generator drain owner")),
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Drain {
    pub generator: ObjectId,
    pub head: u64,
    pub home: CompartmentId,
    pub owner: Owner,
    pub fulfilled: u64,
    pub rejected: u64,
}

impl Drain {
    pub(crate) fn decode(bytes: &[u8]) -> Result<Self, StoreError> {
        if bytes.len() != 57 {
            return Err(corrupt("invalid async generator drain width"));
        }
        let drain = Self {
            generator: ObjectId::read(&bytes[..8])?,
            head: nonzero(&bytes[8..16])?,
            home: CompartmentId(u64_record(&bytes[16..24])?),
            owner: decode_owner(bytes[24..41].try_into().expect("owner width"))?,
            fulfilled: u64_record(&bytes[41..49])?,
            rejected: u64_record(&bytes[49..57])?,
        };
        let valid = match drain.owner {
            Owner::Reaction(..) => {
                drain.fulfilled != 0 && drain.rejected != 0 && drain.fulfilled != drain.rejected
            }
            Owner::Job(_) => (drain.fulfilled == 0) != (drain.rejected == 0),
        };
        if !valid || (drain.fulfilled | drain.rejected) & INTERNAL_CALLABLE_BIT != 0 {
            return Err(corrupt("invalid async generator drain callbacks"));
        }
        Ok(drain)
    }

    pub(crate) fn change(self, token: u64) -> Change {
        Change::Put(
            key(b"-drain/", token, &[]),
            [
                self.generator.to_bytes().as_slice(),
                &self.head.to_be_bytes(),
                &self.home.0.to_be_bytes(),
                &encode_owner(self.owner),
                &self.fulfilled.to_be_bytes(),
                &self.rejected.to_be_bytes(),
            ]
            .concat(),
        )
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Handler {
    pub fulfilled: bool,
    pub token: u64,
    pub head: u64,
    pub home: CompartmentId,
    pub owner: Owner,
}

impl Handler {
    pub(crate) fn decode(bytes: &[u8]) -> Result<Self, StoreError> {
        if bytes.len() != 42 || bytes[0] > 1 {
            return Err(corrupt("invalid async generator handler"));
        }
        Ok(Self {
            fulfilled: bytes[0] == 0,
            token: nonzero(&bytes[1..9])?,
            head: nonzero(&bytes[9..17])?,
            home: CompartmentId(u64_record(&bytes[17..25])?),
            owner: decode_owner(bytes[25..].try_into().expect("owner width"))?,
        })
    }

    pub(crate) fn change(self, object: u64) -> Change {
        Change::Put(
            key(b"-handler/", object, &[]),
            [
                &[u8::from(!self.fulfilled)],
                self.token.to_be_bytes().as_slice(),
                &self.head.to_be_bytes(),
                &self.home.0.to_be_bytes(),
                &encode_owner(self.owner),
            ]
            .concat(),
        )
    }
}

pub(crate) fn handler_callable(id: u64) -> CallableId {
    CallableId(id | INTERNAL_CALLABLE_BIT)
}
