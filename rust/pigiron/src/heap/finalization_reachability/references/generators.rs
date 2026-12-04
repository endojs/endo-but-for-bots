//! Local generator state at a quiescent native-68 boundary. A reverse
//! coordinate never supplies an independent execution root.
use super::super::generator_slots;
use super::{Artifact, Compartment, Identity, LocalFact, LocalNode, Obj, Strong};
use crate::{
    heap::{
        async_generators::{AwaitOwner, FrameHeader, Header, Request},
        continuation::{GeneratorHeader, ResumeOwner, SuspensionId},
        corrupt,
        promise::nonzero_word,
        ObjectId,
    },
    store::{PointKey, Space, StoreError},
};
use LocalNode::{AsyncGeneratorDrain, Continuation, PromiseCapability};

fn coordinate(bytes: &[u8]) -> Result<(ObjectId, u64), StoreError> {
    let (owner, ordinal) = bytes
        .split_at_checked(8)
        .ok_or_else(|| corrupt("short async-generator request coordinate"))?;
    Ok((ObjectId::read(owner)?, nonzero_word(ordinal)?))
}

fn frame(facts: &mut Vec<LocalFact>, from: LocalNode, layout: GeneratorHeader) {
    for target in [
        Artifact(layout.artifact),
        Obj(layout.callee),
        Compartment(layout.home.0),
        Obj(layout.global),
    ] {
        facts.push(Strong(from, target));
    }
}

fn node(id: SuspensionId) -> LocalNode {
    match id {
        SuspensionId::Generator(owner) => Obj(owner),
        SuspensionId::AsyncGenerator(id) => Continuation(id.0),
        SuspensionId::Async(_) => unreachable!("ordinary async ownership has separate addresses"),
    }
}

fn project(facts: &mut Vec<LocalFact>, role: generator_slots::Role) -> Result<(), StoreError> {
    use generator_slots::Role::*;
    match role {
        Slot { owner, index, slot } => {
            let owner = node(owner);
            facts.push(LocalFact::GeneratorSlot {
                owner,
                index,
                kind: super::slot_kind(&slot),
            });
            super::slot_edges(facts, owner, slot)?;
        }
        Delegate {
            owner,
            site_offset,
            adapted,
            iterator,
            next,
        } => {
            let owner = node(owner);
            facts.push(LocalFact::GeneratorDelegate {
                owner,
                site_offset,
                adapted,
            });
            super::add_value(facts, owner, iterator)?;
            super::add_value(facts, owner, next)?;
        }
        IteratorClose {
            owner,
            acquire_offset,
            kind,
            value,
        } => {
            let owner = node(owner);
            facts.push(LocalFact::GeneratorIteratorClose {
                owner,
                acquire_offset,
                kind,
            });
            super::add_value(facts, owner, value)?;
        }
        LiteralOwner {
            target,
            owner,
            index,
        } => {
            facts.push(LocalFact::GeneratorLiteralOwner {
                target,
                owner: node(owner),
                index,
            });
        }
    }
    Ok(())
}

pub(super) fn decode(
    facts: &mut Vec<LocalFact>,
    key: &PointKey,
    record: &[u8],
) -> Result<bool, StoreError> {
    if key.space != Space::Execution {
        return Ok(false);
    }
    if let Some(role) = generator_slots::decode_point(key, record)? {
        project(facts, role)?;
        return Ok(true);
    }
    if let Some(owner) = key.key.strip_prefix(b"script-generator-frame/") {
        let layout = GeneratorHeader::decode(record, true)?;
        frame(facts, Obj(ObjectId::read(owner)?), layout);
        return Ok(true);
    }
    let Some(suffix) = key.key.strip_prefix(b"script-async-generator") else {
        return Ok(false);
    };
    if let Some(owner) = suffix.strip_prefix(b"/") {
        let from = Obj(ObjectId::read(owner)?);
        let header = Header::decode(record)?;
        header.validate_committed()?;
        facts.push(Strong(from, Compartment(header.home.0)));
        if header.activation.0 != 0 {
            facts.push(Strong(from, Continuation(header.activation.0)));
        }
        if header.drain != 0 {
            facts.push(Strong(from, AsyncGeneratorDrain(header.drain)));
        }
    } else if let Some(bytes) = suffix.strip_prefix(b"-request/") {
        let (owner, _) = coordinate(bytes)?;
        let request = Request::decode(record, super::super::PROFILE)?;
        facts.push(Strong(Obj(owner), PromiseCapability(request.capability.0)));
        facts.extend(Identity::from_value(request.value)?.map(|id| Strong(Obj(owner), id.into())));
    } else if let Some(capability) = suffix.strip_prefix(b"-capability/") {
        nonzero_word(capability)?;
        coordinate(record)?;
    } else if let Some(id) = suffix.strip_prefix(b"-await-owner/") {
        let from = Continuation(nonzero_word(id)?);
        let state = AwaitOwner::decode(record)?;
        if !matches!(state.owner, ResumeOwner::PendingReaction(_)) {
            return Err(corrupt(
                "runnable async-generator Await in quiescent inventory",
            ));
        }
        facts.push(Strong(
            from,
            Obj(ObjectId::read(&state.awaited.0.to_be_bytes())?),
        ));
    } else if let Some(id) = suffix.strip_prefix(b"-frame/") {
        let from = Continuation(nonzero_word(id)?);
        let header = FrameHeader::decode(record)?;
        facts.push(Strong(from, Obj(header.generator)));
        frame(facts, from, header.layout);
    } else {
        return Ok(false);
    }
    Ok(true)
}
