//! Independently addressed profile 29 Promise combinator records.

use pigiron_promise_jobs::{CompartmentId, ValueId};

use super::{corrupt, u32_record, u64_record, Heap, Object, ObjectId, ObjectKind, Value};
use crate::store::{Change, PointKey, Space, StoreError, StoreGroup};

use super::promise_aggregate::MAX_AGGREGATE_ELEMENTS;

pub(super) const OBJECT_TAG: u8 = 0x1b;
const AGGREGATE_PREFIX: &[u8] = b"script-promise-combinator/";
const ELEMENT_PREFIX: &[u8] = b"script-promise-combinator-element/";
const SLOT_PREFIX: &[u8] = b"script-promise-combinator-slot/";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Kind {
    AllSettled = 0,
    Any = 1,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Phase {
    Enumerating = 0,
    Exhausted = 1,
    Abandoned = 2,
}

impl Phase {
    pub(crate) fn sentinel(self) -> u32 {
        u32::from(self != Self::Exhausted)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Aggregate {
    pub home: CompartmentId,
    pub kind: Kind,
    pub result: ValueId,
    pub resolve: ValueId,
    pub reject: ValueId,
    pub admitted: u32,
    pub armed: u32,
    pub remaining: u32,
    pub phase: Phase,
}

impl Aggregate {
    pub(super) const WIDTH: usize = 46;

    fn encode(self) -> Vec<u8> {
        [
            &[self.kind as u8],
            self.home.0.to_be_bytes().as_slice(),
            &self.result.0.to_be_bytes(),
            &self.resolve.0.to_be_bytes(),
            &self.reject.0.to_be_bytes(),
            &self.admitted.to_be_bytes(),
            &self.armed.to_be_bytes(),
            &self.remaining.to_be_bytes(),
            &[self.phase as u8],
        ]
        .concat()
    }

    pub(super) fn decode(record: &[u8]) -> Result<Self, StoreError> {
        if record.len() != Self::WIDTH {
            return Err(corrupt("invalid Promise combinator aggregate width"));
        }
        let aggregate = Self {
            kind: match record[0] {
                0 => Kind::AllSettled,
                1 => Kind::Any,
                _ => return Err(corrupt("invalid Promise combinator kind")),
            },
            home: CompartmentId(u64_record(&record[1..9])?),
            result: ValueId(nonzero(&record[9..17])?),
            resolve: ValueId(nonzero(&record[17..25])?),
            reject: ValueId(nonzero(&record[25..33])?),
            admitted: u32_record(&record[33..37])?,
            armed: u32_record(&record[37..41])?,
            remaining: u32_record(&record[41..45])?,
            phase: match record[45] {
                0 => Phase::Enumerating,
                1 => Phase::Exhausted,
                2 => Phase::Abandoned,
                _ => return Err(corrupt("invalid Promise combinator phase")),
            },
        };
        aggregate.validate_counts()?;
        Ok(aggregate)
    }

    fn validate_counts(self) -> Result<(), StoreError> {
        let sentinel = self.phase.sentinel();
        if self.admitted > MAX_AGGREGATE_ELEMENTS
            || self.armed > self.admitted
            || self.admitted - self.armed > sentinel
            || self.remaining < sentinel
            || self.remaining > self.armed + sentinel
        {
            return Err(corrupt("invalid Promise combinator counts"));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Role {
    Fulfill = 0,
    Reject = 1,
    AnyReject = 2,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Element {
    pub role: Role,
    pub home: CompartmentId,
    pub aggregate: u64,
    pub index: u32,
}

impl Element {
    pub(super) const WIDTH: usize = 21;

    fn encode(self) -> Vec<u8> {
        [
            &[self.role as u8],
            self.home.0.to_be_bytes().as_slice(),
            &self.aggregate.to_be_bytes(),
            &self.index.to_be_bytes(),
        ]
        .concat()
    }

    pub(super) fn decode(record: &[u8]) -> Result<Self, StoreError> {
        if record.len() != Self::WIDTH {
            return Err(corrupt("invalid Promise combinator element width"));
        }
        let role = match record[0] {
            0 => Role::Fulfill,
            1 => Role::Reject,
            2 => Role::AnyReject,
            _ => return Err(corrupt("invalid Promise combinator element role")),
        };
        let index = u32_record(&record[17..])?;
        if index >= MAX_AGGREGATE_ELEMENTS {
            return Err(corrupt("invalid Promise combinator element index"));
        }
        Ok(Self {
            role,
            home: CompartmentId(u64_record(&record[1..9])?),
            aggregate: nonzero(&record[9..17])?,
            index,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Slot {
    pub fulfill: Option<ObjectId>,
    pub reject: Option<ObjectId>,
    pub filled: Option<ValueId>,
}

impl Slot {
    pub(super) const WIDTH: usize = 24;

    pub(crate) fn owner(self, kind: Kind, role: Role) -> Option<ObjectId> {
        match (kind, role) {
            (Kind::AllSettled, Role::Fulfill) => self.fulfill,
            (Kind::AllSettled, Role::Reject) | (Kind::Any, Role::AnyReject) => self.reject,
            _ => None,
        }
    }

    fn encode(self) -> Vec<u8> {
        [
            self.fulfill.map_or([0; 8], ObjectId::to_bytes),
            self.reject.map_or([0; 8], ObjectId::to_bytes),
            self.filled.map_or(0, |id| id.0).to_be_bytes(),
        ]
        .concat()
    }

    pub(super) fn decode(record: &[u8]) -> Result<Self, StoreError> {
        if record.len() != Self::WIDTH {
            return Err(corrupt("invalid Promise combinator slot width"));
        }
        let object_id = |bytes: &[u8]| {
            if bytes == [0; 8] {
                Ok(None)
            } else {
                ObjectId::read(bytes).map(Some)
            }
        };
        let filled = u64_record(&record[16..])?;
        Ok(Self {
            fulfill: object_id(&record[..8])?,
            reject: object_id(&record[8..16])?,
            filled: (filled != 0).then_some(ValueId(filled)),
        })
    }
}

fn nonzero(record: &[u8]) -> Result<u64, StoreError> {
    let id = u64_record(record)?;
    if id == 0 {
        return Err(corrupt("zero Promise combinator identity"));
    }
    Ok(id)
}

fn point(prefix: &[u8], id: &[u8; 8], tail: &[u8]) -> PointKey {
    PointKey {
        space: Space::Execution,
        key: [prefix, id.as_slice(), tail].concat(),
    }
}

pub(super) fn aggregate_key(id: u64) -> PointKey {
    point(AGGREGATE_PREFIX, &id.to_be_bytes(), &[])
}

pub(super) fn element_key(id: ObjectId) -> PointKey {
    point(ELEMENT_PREFIX, &id.to_bytes(), &[])
}

pub(super) fn slot_key(id: u64, index: u32) -> PointKey {
    point(SLOT_PREFIX, &id.to_be_bytes(), &index.to_be_bytes())
}

impl<G: StoreGroup> Heap<'_, G> {
    pub(crate) fn is_combinator_element(&mut self, id: ObjectId) -> Result<bool, StoreError> {
        Ok(matches!(self.object(id)?, Object::PromiseCombinatorElement))
    }

    pub(crate) fn allocate_combinator_element(
        &mut self,
        element: Element,
    ) -> Result<ObjectId, StoreError> {
        self.require_combinators()?;
        let id = self.allocate_object_with(Object::PromiseCombinatorElement, |id| {
            vec![Change::Put(element_key(id), element.encode())]
        })?;
        self.define_function_metadata_length_first(id, Vec::new(), 1)?;
        Ok(id)
    }

    fn require_combinators(&self) -> Result<(), StoreError> {
        if !self.script_profile().has_promise_combinators() {
            return Err(corrupt("Promise combinator requires checkpoint format 29"));
        }
        Ok(())
    }

    fn combinator_record(&mut self, key: &PointKey, width: usize) -> Result<Vec<u8>, StoreError> {
        self.group
            .read_bounded(key, width)?
            .ok_or_else(|| corrupt("missing Promise combinator record"))
    }

    pub(crate) fn combinator_element(&mut self, id: ObjectId) -> Result<Element, StoreError> {
        if !self.is_combinator_element(id)? {
            return Err(corrupt("invalid Promise combinator element object kind"));
        }
        Element::decode(&self.combinator_record(&element_key(id), Element::WIDTH)?)
    }

    pub(crate) fn combinator_aggregate(&mut self, id: u64) -> Result<Aggregate, StoreError> {
        self.require_combinators()?;
        if id == 0 {
            return Err(corrupt("zero Promise combinator aggregate identity"));
        }
        let aggregate =
            Aggregate::decode(&self.combinator_record(&aggregate_key(id), Aggregate::WIDTH)?)?;
        if (aggregate.phase == Phase::Enumerating) != self.enumerating_combinators.contains(&id) {
            return Err(corrupt("invalid Promise combinator enumeration frontier"));
        }
        Ok(aggregate)
    }

    pub(crate) fn write_combinator_aggregate(
        &mut self,
        id: u64,
        aggregate: Aggregate,
    ) -> Result<(), StoreError> {
        self.require_combinators()?;
        aggregate.validate_counts()?;
        self.stage(&[Change::Put(aggregate_key(id), aggregate.encode())])?;
        if aggregate.phase == Phase::Enumerating {
            self.enumerating_combinators.insert(id);
        } else {
            self.enumerating_combinators.remove(&id);
        }
        Ok(())
    }

    pub(crate) fn write_combinator_slot(
        &mut self,
        id: u64,
        aggregate: Aggregate,
        index: u32,
        slot: Slot,
    ) -> Result<(), StoreError> {
        self.require_combinators()?;
        aggregate.validate_counts()?;
        self.stage(&[
            Change::Put(aggregate_key(id), aggregate.encode()),
            Change::Put(slot_key(id, index), slot.encode()),
        ])
    }

    pub(crate) fn combinator_slot(
        &mut self,
        id: u64,
        aggregate: Aggregate,
        index: u32,
    ) -> Result<Slot, StoreError> {
        self.require_combinators()?;
        if index >= aggregate.admitted {
            return Err(corrupt("invalid Promise combinator slot index"));
        }
        let slot = Slot::decode(&self.combinator_record(&slot_key(id, index), Slot::WIDTH)?)?;
        if index >= aggregate.armed {
            if slot != Slot::default() {
                return Err(corrupt("invalid unarmed Promise combinator slot"));
            }
            return Ok(slot);
        }

        let reject = slot
            .reject
            .ok_or_else(|| corrupt("missing Promise combinator reject element"))?;
        match (aggregate.kind, slot.fulfill) {
            (Kind::AllSettled, Some(fulfill)) if fulfill != reject => {
                if !self.is_combinator_element(fulfill)? || !self.is_combinator_element(reject)? {
                    return Err(corrupt("invalid Promise combinator slot callback kind"));
                }
            }
            (Kind::Any, None) if self.is_combinator_element(reject)? => {}
            _ => return Err(corrupt("invalid Promise combinator slot callbacks")),
        }

        let outstanding = aggregate.remaining - aggregate.phase.sentinel();
        if (slot.filled.is_none() && outstanding == 0)
            || (slot.filled.is_some() && outstanding == aggregate.armed)
        {
            return Err(corrupt("invalid Promise combinator slot count"));
        }
        Ok(slot)
    }

    pub(crate) fn validate_combinator_slot_payloads(
        &mut self,
        id: u64,
        aggregate: Aggregate,
        index: u32,
        slot: Slot,
    ) -> Result<(), StoreError> {
        let reject = match aggregate.kind {
            Kind::AllSettled => Role::Reject,
            Kind::Any => Role::AnyReject,
        };
        for (function, role) in [(slot.fulfill, Role::Fulfill), (slot.reject, reject)] {
            if let Some(function) = function {
                let expected = Element {
                    role,
                    home: aggregate.home,
                    aggregate: id,
                    index,
                };
                if self.combinator_element(function)? != expected {
                    return Err(corrupt("invalid Promise combinator slot owner"));
                }
            }
        }
        Ok(())
    }

    pub(crate) fn combinator_filled_value(
        &mut self,
        kind: Kind,
        id: ValueId,
    ) -> Result<Value, StoreError> {
        let value = self.promise_value(id)?;
        if kind == Kind::AllSettled {
            match value {
                Value::Object(object) if self.kind(object)? == ObjectKind::Ordinary => {}
                _ => return Err(corrupt("invalid Promise allSettled snapshot")),
            }
        }
        Ok(value)
    }
}

#[cfg(feature = "checkpoint-transfer")]
pub(crate) fn validate_transfer(
    points: &std::collections::BTreeMap<PointKey, Vec<u8>>,
    profile: crate::compiler::ScriptProfile,
    view: &mut impl StoreGroup,
) -> Result<(), StoreError> {
    use super::{object_key, transfer_is_callable};

    let mut heap = Heap::new(view);
    for (key, record) in points {
        if key.space == Space::Heap
            && key.key.first() == Some(&1)
            && record.first() == Some(&OBJECT_TAG)
        {
            let id = ObjectId::read(&key.key[1..])?;
            heap.combinator_element(id)?;
            if points.contains_key(&crate::vm::closure_key(id))
                || points.contains_key(&crate::vm::arrow_this_key(id))
                || points.contains_key(&object_key(id, super::compartment::CONSTRUCTOR))
                || heap.resolver_slots(id)?.is_some()
                || heap.promise_callback(id)?.is_some()
            {
                return Err(corrupt(
                    "incompatible Promise combinator element transfer record",
                ));
            }
        }
        let Some((prefix, suffix)) = [AGGREGATE_PREFIX, ELEMENT_PREFIX, SLOT_PREFIX]
            .into_iter()
            .find_map(|prefix| key.key.strip_prefix(prefix).map(|suffix| (prefix, suffix)))
        else {
            continue;
        };
        if key.space != Space::Execution || !profile.has_promise_combinators() {
            return Err(corrupt(
                "invalid Promise combinator transfer namespace or profile",
            ));
        }

        if prefix == AGGREGATE_PREFIX {
            let id = nonzero(suffix)?;
            let aggregate = heap.combinator_aggregate(id)?;
            let global = crate::vm::compartment_global(heap.group(), aggregate.home.0)?;
            if global.is_none() {
                return Err(corrupt("missing Promise combinator home in transfer"));
            }

            let result = heap.promise_value(aggregate.result)?;
            if !matches!(result, Value::Object(_) | Value::Native(_)) {
                return Err(corrupt("invalid Promise combinator result in transfer"));
            }
            for value_id in [aggregate.resolve, aggregate.reject] {
                let value = heap.promise_value(value_id)?;
                let object = match value {
                    Value::Object(id) => Some(heap.object(id)?),
                    _ => None,
                };
                if !transfer_is_callable(&value, object, profile) {
                    return Err(corrupt("invalid Promise combinator resolver in transfer"));
                }
            }

            let mut remaining = aggregate.phase.sentinel();
            for index in 0..aggregate.admitted {
                let slot = heap.combinator_slot(id, aggregate, index)?;
                heap.validate_combinator_slot_payloads(id, aggregate, index, slot)?;
                if let Some(filled) = slot.filled {
                    heap.combinator_filled_value(aggregate.kind, filled)?;
                } else if index < aggregate.armed {
                    remaining += 1;
                }
            }
            if remaining != aggregate.remaining {
                return Err(corrupt(
                    "invalid Promise combinator remaining count in transfer",
                ));
            }
        } else if prefix == ELEMENT_PREFIX {
            let function = ObjectId::read(suffix)?;
            let element = heap.combinator_element(function)?;
            let aggregate = heap.combinator_aggregate(element.aggregate)?;
            let slot = heap.combinator_slot(element.aggregate, aggregate, element.index)?;
            if slot.owner(aggregate.kind, element.role) != Some(function) {
                return Err(corrupt("orphaned Promise combinator transfer element"));
            }
        } else {
            if suffix.len() != 12 {
                return Err(corrupt("invalid Promise combinator transfer slot key"));
            }
            let id = nonzero(&suffix[..8])?;
            let index = u32_record(&suffix[8..])?;
            let aggregate = heap.combinator_aggregate(id)?;
            if index >= aggregate.admitted {
                return Err(corrupt("orphaned Promise combinator transfer slot"));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_codec_fixture() {
        let aggregate = [
            0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 0,
            0, 0, 0, 3, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 1,
        ];
        let first = [
            0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 9, 0, 0, 0, 0,
        ];
        let mut second = first;
        second[0] = 1;
        let slot = [
            0, 0, 0, 0, 0, 0, 0, 16, 0, 0, 0, 0, 0, 0, 0, 17, 0, 0, 0, 0, 0, 0, 0, 4,
        ];
        let header = Aggregate::decode(&aggregate).unwrap();
        assert_eq!(header.phase, Phase::Exhausted);
        assert_eq!(header.encode(), aggregate);
        let first_element = Element::decode(&first).unwrap();
        assert_eq!(first_element.role, Role::Fulfill);
        assert_eq!(first_element.aggregate, 9);
        assert_eq!(first_element.encode(), first);
        assert_eq!(Element::decode(&second).unwrap().encode(), second);
        let armed_slot = Slot::decode(&slot).unwrap();
        assert_eq!(armed_slot.filled, Some(ValueId(4)));
        assert_eq!(armed_slot.encode(), slot);
        assert_eq!(Slot::default().encode(), [0; Slot::WIDTH]);

        assert!(Aggregate::decode(&aggregate[..45]).is_err());
        assert!(Element::decode(&first[..20]).is_err());
        assert!(Slot::decode(&slot[..23]).is_err());
        for (offset, invalid) in [(0, 2), (16, 0), (36, 0), (40, 0), (44, 2), (45, 0), (45, 3)] {
            let mut broken = aggregate;
            broken[offset] = invalid;
            assert!(Aggregate::decode(&broken).is_err());
        }
    }
}
