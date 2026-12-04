//! Bounded indexed joins for native-68 Promise aggregate records. The caller
//! owns source completeness and the graph; reverse links confer no roots.

use core::ops::Bound;
use std::collections::{btree_map::Entry, BTreeMap, BTreeSet};

use pigiron_promise_jobs::{CompartmentId, ValueId};

use super::{
    authority, combinators, promise_relationships, references::LocalNode, Identity, PROFILE,
};
use crate::{
    heap::{
        bound_function, compartment, corrupt, decode_admitted_object, promise, promise_aggregate,
        promise_combinators::{self as multiple, Element, Kind, Phase, Role, Slot},
        promise_finally, Object, ObjectId,
    },
    store::{PointKey, Space, StoreError},
    vm::closures::{ARROW_RECEIVER_PREFIX, CLOSURE_PREFIX},
};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Family {
    All,
    Multiple,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Key {
    Aggregate(u64),
    Callback(ObjectId),
    Slot(Family, u64, u32),
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Joined {
    edges: [Option<(LocalNode, LocalNode)>; 4],
}

impl Joined {
    fn from_values(
        from: LocalNode,
        home: Option<CompartmentId>,
        values: [Option<ValueId>; 3],
    ) -> Self {
        let [one, two, three] = values.map(|v| v.map(|id| (from, LocalNode::PromiseValue(id.0))));
        Self {
            edges: [
                home.map(|id| (from, LocalNode::Compartment(id.0))),
                one,
                two,
                three,
            ],
        }
    }

    fn element(owner: ObjectId, home: CompartmentId, aggregate: LocalNode) -> Self {
        let from = LocalNode::Object(owner);
        Self {
            edges: [
                Some((from, LocalNode::Compartment(home.0))),
                Some((from, aggregate)),
                None,
                None,
            ],
        }
    }

    pub(crate) fn edges(self) -> impl Iterator<Item = (LocalNode, LocalNode)> {
        self.edges.into_iter().flatten()
    }
}

#[derive(Clone, Copy)]
enum Aggregate {
    All(promise_aggregate::Aggregate),
    Multiple(multiple::Aggregate),
}

#[derive(Clone, Copy)]
enum Callback {
    Executor {
        home: CompartmentId,
        resolve: Option<ValueId>,
        reject: Option<ValueId>,
    },
    All {
        home: CompartmentId,
        aggregate: u64,
        index: u32,
    },
    Multiple(Element),
}

#[derive(Clone, Copy)]
enum SlotRow {
    All {
        callback: ObjectId,
        value: Option<ValueId>,
    },
    Multiple(Slot),
}

impl SlotRow {
    fn filled(self) -> Option<ValueId> {
        match self {
            Self::All { value, .. } => value,
            Self::Multiple(slot) => slot.filled,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Extent {
    count: u32,
    filled: u32,
    end: u32,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum Brand {
    Ordinary,
    Function,
    Element,
}

#[derive(Default)]
pub(crate) struct Image {
    keys: BTreeSet<Key>,
    aggregates: BTreeMap<u64, Aggregate>,
    callbacks: BTreeMap<ObjectId, Callback>,
    slots: BTreeMap<(Family, u64, u32), SlotRow>,
    extents: BTreeMap<(Family, u64), Extent>,
    brands: BTreeMap<ObjectId, Brand>,
    conflicts: BTreeSet<ObjectId>,
    undefined_values: BTreeSet<u64>,
}

fn insert<K: Ord, V>(
    index: &mut BTreeMap<K, V>,
    key: K,
    value: V,
    reason: &'static str,
) -> Result<(), StoreError> {
    match index.entry(key) {
        Entry::Vacant(entry) => {
            entry.insert(value);
            Ok(())
        }
        Entry::Occupied(_) => Err(corrupt(reason)),
    }
}

fn conflicting_companion(key: &PointKey) -> Result<Option<ObjectId>, StoreError> {
    let address = key.key.as_slice();
    let owner = match key.space {
        Space::Heap => address.strip_prefix(&[compartment::CONSTRUCTOR]),
        Space::Execution => [
            CLOSURE_PREFIX,
            ARROW_RECEIVER_PREFIX,
            promise::RESOLVER_PREFIX,
            promise_finally::KEY_PREFIX,
        ]
        .into_iter()
        .find_map(|prefix| address.strip_prefix(prefix))
        .or_else(|| {
            let (owner, suffix) = address
                .strip_prefix(bound_function::KEY_PREFIX)?
                .split_at_checked(8)?;
            (suffix == [bound_function::HEADER]).then_some(owner)
        }),
        _ => None,
    };
    owner.map(ObjectId::read).transpose()
}

impl Image {
    /// Observe one record. True means its edges belong to this join.
    /// Auxiliary object brands and exclusion markers continue through their
    /// own classifiers. Private scheduler handler headers are declined.
    pub(crate) fn observe(&mut self, key: &PointKey, record: &[u8]) -> Result<bool, StoreError> {
        if key.space == Space::Heap && key.key.first() == Some(&1) {
            if !matches!(record.first(), Some(&1 | &4 | &multiple::OBJECT_TAG)) {
                return Ok(false);
            }
            let owner = ObjectId::read(&key.key[1..])?;
            let brand = match decode_admitted_object(record, PROFILE)? {
                Object::Ordinary => Brand::Ordinary,
                Object::Function => Brand::Function,
                Object::PromiseCombinatorElement => Brand::Element,
                _ => unreachable!("matched aggregate support header"),
            };
            insert(
                &mut self.brands,
                owner,
                brand,
                "duplicate aggregate object header",
            )?;
            if brand == Brand::Element {
                self.keys.insert(Key::Callback(owner));
                return Ok(true);
            }
            return Ok(false);
        }
        if let Some(owner) = conflicting_companion(key)? {
            self.conflicts.insert(owner);
            return Ok(false);
        }
        if key.space != Space::Execution {
            return Ok(false);
        }
        if let Some(id) = key.key.strip_prefix(promise::VALUE_PREFIX) {
            if record == [0] {
                self.undefined_values.insert(promise::nonzero_word(id)?);
            }
            return Ok(false);
        }

        use combinators::Role::*;
        let key = match combinators::decode_point(key, record)? {
            Some(Executor {
                owner,
                home,
                resolve,
                reject,
            }) => self.callback(
                owner,
                Callback::Executor {
                    home,
                    resolve,
                    reject,
                },
            )?,
            Some(AllElement {
                owner,
                home,
                aggregate,
                index,
            }) => self.callback(
                owner,
                Callback::All {
                    home,
                    aggregate,
                    index,
                },
            )?,
            Some(Element { owner, element }) => {
                self.callback(owner, Callback::Multiple(element))?
            }
            Some(AllAggregate {
                id,
                home,
                resolve,
                count,
                remaining,
                open,
            }) => self.aggregate(
                id,
                self::Aggregate::All(promise_aggregate::Aggregate {
                    home,
                    resolve,
                    count,
                    remaining,
                    open,
                }),
            )?,
            Some(Aggregate { id, state }) => {
                self.aggregate(id, self::Aggregate::Multiple(state))?
            }
            Some(AllSlot {
                aggregate,
                index,
                callback,
                value,
            }) => self.slot(
                Family::All,
                aggregate,
                index,
                SlotRow::All { callback, value },
            )?,
            Some(Slot {
                aggregate,
                index,
                slot,
            }) => self.slot(Family::Multiple, aggregate, index, SlotRow::Multiple(slot))?,
            _ => return Ok(false),
        };
        self.keys.insert(key);
        Ok(true)
    }

    fn aggregate(&mut self, id: u64, aggregate: Aggregate) -> Result<Key, StoreError> {
        insert(
            &mut self.aggregates,
            id,
            aggregate,
            "duplicate Promise aggregate identity",
        )?;
        Ok(Key::Aggregate(id))
    }

    fn callback(&mut self, owner: ObjectId, callback: Callback) -> Result<Key, StoreError> {
        insert(
            &mut self.callbacks,
            owner,
            callback,
            "duplicate or conflicting Promise aggregate callback",
        )?;
        Ok(Key::Callback(owner))
    }

    fn slot(
        &mut self,
        family: Family,
        id: u64,
        index: u32,
        slot: SlotRow,
    ) -> Result<Key, StoreError> {
        insert(
            &mut self.slots,
            (family, id, index),
            slot,
            "duplicate Promise aggregate slot",
        )?;
        let extent = self.extents.entry((family, id)).or_default();
        // Unique indices and their validated runtime bound keep these sums
        // within MAX_AGGREGATE_ELEMENTS.
        extent.count += 1;
        extent.filled += u32::from(slot.filled().is_some());
        extent.end = extent.end.max(index + 1);
        Ok(Key::Slot(family, id, index))
    }

    pub(crate) fn next_key(&self, after: Option<Key>) -> Option<Key> {
        let start = after.map_or(Bound::Unbounded, Bound::Excluded);
        self.keys.range((start, Bound::Unbounded)).next().copied()
    }

    fn check_extent(
        &self,
        family: Family,
        id: u64,
        count: u32,
        armed: u32,
        outstanding: u32,
    ) -> Result<(), StoreError> {
        let extent = self.extents.get(&(family, id)).copied().unwrap_or_default();
        if extent.count != count || extent.end != count {
            return Err(corrupt(
                "Promise aggregate slot extent disagrees with header",
            ));
        }
        if armed.checked_sub(extent.filled) != Some(outstanding) {
            return Err(corrupt(
                "Promise aggregate filled count disagrees with header",
            ));
        }
        Ok(())
    }

    fn check_callback(&self, owner: ObjectId, brand: Brand) -> Result<Callback, StoreError> {
        if self.brands.get(&owner) != Some(&brand) || self.conflicts.contains(&owner) {
            return Err(corrupt(
                "wrong or conflicting Promise aggregate callback brand",
            ));
        }
        self.callbacks
            .get(&owner)
            .copied()
            .ok_or_else(|| corrupt("missing Promise aggregate callback companion"))
    }

    fn check_value(
        scheduler: &promise_relationships::Image,
        authority: &authority::Image,
        id: ValueId,
        callable: bool,
    ) -> Result<Option<Identity>, StoreError> {
        let value = scheduler.require_capture_value(id.0, callable)?;
        if let Some(Identity::ByteOut {
            authority: owner,
            operation,
        }) = value
        {
            authority.require_endowment(owner, operation)?;
        }
        Ok(value)
    }

    fn all(&self, id: u64) -> Result<promise_aggregate::Aggregate, StoreError> {
        match self.aggregates.get(&id) {
            Some(Aggregate::All(state)) => Ok(*state),
            _ => Err(corrupt("missing or wrong Promise.all aggregate")),
        }
    }

    fn multiple(&self, id: u64) -> Result<multiple::Aggregate, StoreError> {
        match self.aggregates.get(&id) {
            Some(Aggregate::Multiple(state)) => Ok(*state),
            _ => Err(corrupt("missing or wrong Promise combinator aggregate")),
        }
    }

    fn all_slot(&self, id: u64, index: u32) -> Result<(ObjectId, Option<ValueId>), StoreError> {
        match self.slots.get(&(Family::All, id, index)) {
            Some(SlotRow::All { callback, value }) => Ok((*callback, *value)),
            _ => Err(corrupt("missing Promise.all slot")),
        }
    }

    fn multi_slot(&self, id: u64, index: u32) -> Result<Slot, StoreError> {
        match self.slots.get(&(Family::Multiple, id, index)) {
            Some(SlotRow::Multiple(slot)) => Ok(*slot),
            _ => Err(corrupt("missing Promise combinator slot")),
        }
    }

    /// Verify one indexed role. Slot completeness is checked from maintained
    /// count/max/fill summaries; per-slot callbacks and reverse links are
    /// checked separately with a fixed number of probes.
    pub(crate) fn verify(
        &self,
        key: Key,
        authority: &authority::Image,
        scheduler: &promise_relationships::Image,
    ) -> Result<Joined, StoreError> {
        match key {
            Key::Aggregate(id) => self.verify_aggregate(id, authority, scheduler),
            Key::Callback(owner) => self.verify_callback(owner, authority, scheduler),
            Key::Slot(Family::All, id, index) => {
                let state = self.all(id)?;
                let (callback, value) = self.all_slot(id, index)?;
                self.check_all_element(state, callback, id, index)?;
                if let Some(value) = value {
                    Self::check_value(scheduler, authority, value, false)?;
                }
                Ok(Joined::from_values(
                    LocalNode::PromiseAll(id),
                    None,
                    [value, None, None],
                ))
            }
            Key::Slot(Family::Multiple, id, index) => {
                let state = self.multiple(id)?;
                let slot = self.multi_slot(id, index)?;
                self.check_multi_slot(state, id, index, slot)?;
                if let Some(filled) = slot.filled {
                    let value = Self::check_value(scheduler, authority, filled, false)?;
                    if state.kind == Kind::AllSettled
                        && !matches!(value, Some(Identity::Object(owner)) if self.brands.get(&owner) == Some(&Brand::Ordinary))
                    {
                        return Err(corrupt("invalid Promise allSettled snapshot object"));
                    }
                }
                Ok(Joined::from_values(
                    LocalNode::PromiseCombinator(id),
                    None,
                    [slot.filled, None, None],
                ))
            }
        }
    }

    fn verify_aggregate(
        &self,
        id: u64,
        authority: &authority::Image,
        scheduler: &promise_relationships::Image,
    ) -> Result<Joined, StoreError> {
        let Some(aggregate) = self.aggregates.get(&id).copied() else {
            return Err(corrupt("missing Promise aggregate header"));
        };
        scheduler.require_external_identity(id)?;
        match aggregate {
            Aggregate::All(state) => {
                authority.require_compartment(state.home.0)?;
                // The original Promise.all writer leaves its sentinel in
                // place when guest iterator work exits abruptly.
                self.check_extent(
                    Family::All,
                    id,
                    state.count,
                    state.count,
                    state.remaining - u32::from(state.open),
                )?;
                Self::check_value(scheduler, authority, state.resolve, true)?;
                Ok(Joined::from_values(
                    LocalNode::PromiseAll(id),
                    Some(state.home),
                    [Some(state.resolve), None, None],
                ))
            }
            Aggregate::Multiple(state) => {
                authority.require_compartment(state.home.0)?;
                self.check_extent(
                    Family::Multiple,
                    id,
                    state.admitted,
                    state.armed,
                    state.remaining - state.phase.sentinel(),
                )?;
                if !matches!(
                    Self::check_value(scheduler, authority, state.result, false)?,
                    Some(Identity::Object(_) | Identity::Intrinsic(_) | Identity::ByteOut { .. })
                ) {
                    return Err(corrupt("invalid Promise combinator capability result"));
                }
                Self::check_value(scheduler, authority, state.resolve, true)?;
                Self::check_value(scheduler, authority, state.reject, true)?;
                Ok(Joined::from_values(
                    LocalNode::PromiseCombinator(id),
                    Some(state.home),
                    [Some(state.result), Some(state.resolve), Some(state.reject)],
                ))
            }
        }
    }

    fn verify_callback(
        &self,
        owner: ObjectId,
        authority: &authority::Image,
        scheduler: &promise_relationships::Image,
    ) -> Result<Joined, StoreError> {
        let brand = self
            .brands
            .get(&owner)
            .copied()
            .ok_or_else(|| corrupt("missing Promise aggregate callback header"))?;
        match self.check_callback(owner, brand)? {
            Callback::Executor {
                home,
                resolve,
                reject,
            } if brand == Brand::Function => {
                authority.require_compartment(home.0)?;
                for id in resolve.into_iter().chain(reject) {
                    if self.undefined_values.contains(&id.0) {
                        return Err(corrupt("undefined Promise executor capture must be absent"));
                    }
                    // A user constructor may call the executor with invalid
                    // arguments, then leave those captures after a caught error.
                    Self::check_value(scheduler, authority, id, false)?;
                }
                Ok(Joined::from_values(
                    LocalNode::Object(owner),
                    Some(home),
                    [resolve, reject, None],
                ))
            }
            Callback::All {
                home,
                aggregate,
                index,
            } if brand == Brand::Function => {
                let state = self.all(aggregate)?;
                let (callback, _) = self.all_slot(aggregate, index)?;
                if callback != owner {
                    return Err(corrupt("Promise.all slot names a different callback"));
                }
                self.check_all_element(state, owner, aggregate, index)?;
                Ok(Joined::element(
                    owner,
                    home,
                    LocalNode::PromiseAll(aggregate),
                ))
            }
            Callback::Multiple(element) if brand == Brand::Element => {
                let state = self.multiple(element.aggregate)?;
                let slot = self.multi_slot(element.aggregate, element.index)?;
                if slot.owner(state.kind, element.role) != Some(owner) {
                    return Err(corrupt(
                        "Promise combinator slot names a different callback",
                    ));
                }
                self.check_multi_slot(state, element.aggregate, element.index, slot)?;
                Ok(Joined::element(
                    owner,
                    element.home,
                    LocalNode::PromiseCombinator(element.aggregate),
                ))
            }
            _ => Err(corrupt(
                "wrong Promise aggregate callback role for object brand",
            )),
        }
    }

    fn check_all_element(
        &self,
        state: promise_aggregate::Aggregate,
        callback: ObjectId,
        id: u64,
        index: u32,
    ) -> Result<(), StoreError> {
        if index >= state.count
            || !matches!(
                self.check_callback(callback, Brand::Function)?,
                Callback::All { home, aggregate, index: actual }
                    if home == state.home && aggregate == id && index == actual
            )
        {
            return Err(corrupt("inconsistent Promise.all callback coordinates"));
        }
        Ok(())
    }

    fn check_multi_slot(
        &self,
        state: multiple::Aggregate,
        id: u64,
        index: u32,
        slot: Slot,
    ) -> Result<(), StoreError> {
        if state.phase == Phase::Enumerating || index >= state.admitted {
            return Err(corrupt("invalid Promise combinator phase or slot index"));
        }
        if index >= state.armed {
            if slot != Slot::default() {
                return Err(corrupt("nonempty unarmed Promise combinator slot"));
            }
            return Ok(());
        }
        let reject = slot
            .reject
            .ok_or_else(|| corrupt("missing armed Promise combinator reject callback"))?;
        let reject_role = match (state.kind, slot.fulfill) {
            (Kind::AllSettled, Some(fulfill)) if fulfill != reject => {
                self.check_multi_element(state.home, id, index, fulfill, Role::Fulfill)?;
                Role::Reject
            }
            (Kind::Any, None) => Role::AnyReject,
            _ => return Err(corrupt("invalid armed Promise combinator callback roles")),
        };
        self.check_multi_element(state.home, id, index, reject, reject_role)
    }

    fn check_multi_element(
        &self,
        home: CompartmentId,
        id: u64,
        index: u32,
        owner: ObjectId,
        role: Role,
    ) -> Result<(), StoreError> {
        let expected = Element {
            role,
            home,
            aggregate: id,
            index,
        };
        if !matches!(self.check_callback(owner, Brand::Element)?, Callback::Multiple(actual) if actual == expected)
        {
            return Err(corrupt(
                "inconsistent Promise combinator callback coordinates",
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
