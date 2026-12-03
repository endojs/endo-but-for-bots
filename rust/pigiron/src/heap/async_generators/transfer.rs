//! Enumerate activation and FIFO ownership only for explicit logical transfer.

use std::collections::{BTreeMap, BTreeSet};

use super::{key, object_word, FrameHeader, Header, Kind, Request, State, OBJECT_TAG};
use crate::{
    compiler::{AsyncGeneratorMode, ScriptProfile},
    heap::{
        class_transfer::{allocation_frontier, validate_private_guest_value},
        compartment::CONSTRUCTOR,
        continuation::GENERATOR_TABLES,
        corrupt,
        generator_transfer::validate_home_admission,
        method_home::method_home_key,
        method_transfer::validate_explicit_generator_prototype,
        object_key,
        promise::resolver_key,
        Heap, ObjectId,
    },
    store::{PointKey, Space, StoreError, StoreGroup},
    vm::{arrow_this_key, closure_key, compartment_global, validate_async_generator_frame},
};

type Points = BTreeMap<PointKey, Vec<u8>>;

struct Ownership<'a> {
    points: &'a Points,
    remaining: BTreeSet<&'a PointKey>,
    capabilities: BTreeSet<u64>,
    promises: BTreeSet<u64>,
    object_frontier: u64,
    promise_frontier: u64,
    profile: ScriptProfile,
}

impl<'a> Ownership<'a> {
    fn take(&mut self, point: PointKey) -> Result<&'a [u8], StoreError> {
        if !self.remaining.remove(&point) {
            return Err(corrupt(
                "missing or shared async generator point in transfer",
            ));
        }
        Ok(&self.points[&point])
    }

    fn requests(
        &mut self,
        id: ObjectId,
        header: Header,
        view: &mut impl StoreGroup,
    ) -> Result<(), StoreError> {
        for ordinal in header.head..header.tail {
            let bytes = self.take(key(b"-request/", object_word(id), &ordinal.to_be_bytes()))?;
            let request = Request::decode(bytes, self.profile)?;
            if header.state == State::DrainingQueue
                && ordinal == header.head
                && request.kind != Kind::Return
            {
                return Err(corrupt("draining generator has no head Return"));
            }
            let capability = request.capability.0;
            if capability > self.promise_frontier || !self.capabilities.insert(capability) {
                return Err(corrupt("invalid async generator request capability"));
            }
            let reverse = self.take(key(b"-capability/", capability, &[]))?;
            if reverse != [id.to_bytes(), ordinal.to_be_bytes()].concat() {
                return Err(corrupt("invalid async generator request owner"));
            }
            validate_private_guest_value(
                self.points,
                &request.value,
                self.profile,
                self.object_frontier,
            )?;
            let (pair, home) = Heap::for_initialization(view)
                .open_async_generator_capability(request.capability)?;
            if !self.promises.insert(pair.promise.0)
                || pair.promise.0 > self.object_frontier
                || object_word(pair.resolve) > self.object_frontier
                || object_word(pair.reject) > self.object_frontier
                || compartment_global(view, home.0)?.is_none()
            {
                return Err(corrupt(
                    "invalid async generator request Promise or resolver",
                ));
            }
        }
        Ok(())
    }

    fn frame(&mut self, header: Header, view: &mut impl StoreGroup) -> Result<(), StoreError> {
        let id = header.activation.0;
        if id > self.promise_frontier {
            return Err(corrupt(
                "async generator activation exceeds allocation frontier",
            ));
        }
        let frame = FrameHeader::decode(self.take(key(b"-frame/", id, &[]))?)?;
        validate_home_admission(self.points, view, header.home.0, frame.layout.artifact)?;
        for (table, count) in GENERATOR_TABLES.into_iter().zip(frame.layout.counts) {
            let table = [b"-".as_slice(), table].concat();
            for slot in 0..count {
                self.take(key(&table, id, &slot.to_be_bytes()))?;
            }
        }
        if header.state == State::Executing {
            self.take(key(b"-await-owner/", id, &[]))?;
        }
        use AsyncGeneratorMode::*;
        match frame.mode {
            LoopClose => {
                self.take(key(b"-close/", id, &[]))?;
            }
            DelegatedNext | DelegatedThrow | DelegatedReturn | DelegatedRequest
            | DelegatedUnwrap => {
                self.take(key(b"-delegate/", id, &[]))?;
            }
            _ => {}
        }
        Ok(())
    }
}

pub(crate) fn validate_transfer(
    points: &Points,
    profile: ScriptProfile,
    view: &mut impl StoreGroup,
) -> Result<(), StoreError> {
    super::drain_transfer::validate(points, profile, view)?;
    let mut ownership = Ownership {
        points,
        remaining: points
            .keys()
            .filter(|point| {
                point.key.starts_with(b"script-async-generator")
                    && !point.key.starts_with(b"script-async-generator-drain/")
                    && !point.key.starts_with(b"script-async-generator-handler/")
            })
            .collect(),
        capabilities: BTreeSet::new(),
        promises: BTreeSet::new(),
        object_frontier: allocation_frontier(points, b"object")?,
        promise_frontier: allocation_frontier(points, b"script-promise")?,
        profile,
    };
    let mut cache = BTreeMap::new();
    for (point, bytes) in points {
        if point.space != Space::Heap
            || point.key.first() != Some(&1)
            || bytes.first() != Some(&OBJECT_TAG)
        {
            continue;
        }
        let id = ObjectId::read(&point.key[1..])?;
        if !profile.supports_async_generators()
            || bytes != &[OBJECT_TAG]
            || object_word(id) > ownership.object_frontier
            || [
                closure_key(id),
                method_home_key(id),
                arrow_this_key(id),
                resolver_key(id),
                object_key(id, CONSTRUCTOR),
            ]
            .iter()
            .any(|alias| points.contains_key(alias))
        {
            return Err(corrupt("invalid async generator object in transfer"));
        }
        validate_explicit_generator_prototype(points, profile, view, id)?;
        let header = Header::decode(ownership.take(key(b"/", object_word(id), &[]))?)?;
        header.validate_committed()?;
        if compartment_global(view, header.home.0)?.is_none() {
            return Err(corrupt("unknown async generator home compartment"));
        }
        ownership.requests(id, header, view)?;
        if header.activation.0 != 0 {
            ownership.frame(header, view)?;
            validate_async_generator_frame(view, profile, id, header, &mut cache)?;
        }
        if header.drain != 0 {
            let drain = points
                .get(&key(b"-drain/", header.drain, &[]))
                .ok_or_else(|| corrupt("missing async generator drain"))?;
            if super::Drain::decode(drain)?.generator != id {
                return Err(corrupt("shared async generator drain"));
            }
        }
    }
    if !ownership.remaining.is_empty() {
        return Err(corrupt(
            "orphan or malformed async generator point in transfer",
        ));
    }
    Ok(())
}
