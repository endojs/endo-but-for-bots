//! Join both directions of a parked class slot to an independently verified
//! activation. A constructor owns no frame and a reverse row adds no edge.

use super::super::verified_slots::ExpectedClass;
use super::{
    authority, classes, corrupt, LocalNode, NameCell, Object, ObjectId, PointKey, Role, StoreError,
};
use crate::heap::{
    classes::{ClassBuilder, ClassBuilderOwner, CLASS_BUILDER_OWNER_PREFIX, CLASS_BUILDER_PREFIX},
    continuation::SuspensionId,
    derived::{DERIVED_HERITAGE_OWNER_PREFIX, DERIVED_HERITAGE_PREFIX},
};
use std::{
    collections::BTreeMap,
    ops::Bound::{Excluded, Unbounded},
};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum Activation {
    Async(u64),
    Generator(ObjectId),
    AsyncGenerator(u64),
}

impl Activation {
    pub(crate) fn generator(owner: LocalNode) -> Result<Self, StoreError> {
        match owner {
            LocalNode::Object(id) => Ok(Self::Generator(id)),
            LocalNode::Continuation(id) => Ok(Self::AsyncGenerator(id)),
            _ => Err(corrupt("invalid generator owner for parked class")),
        }
    }

    fn node(self) -> LocalNode {
        match self {
            Self::Generator(id) => LocalNode::Object(id),
            Self::Async(id) | Self::AsyncGenerator(id) => LocalNode::Continuation(id),
        }
    }

    fn address(self, slot: u32) -> ClassBuilderOwner {
        let (kind, id) = match self {
            Self::Async(id) => (0, id),
            Self::Generator(id) => (1, u64::from_be_bytes(id.to_bytes())),
            Self::AsyncGenerator(id) => (2, id),
        };
        ClassBuilderOwner { kind, id, slot }
    }
}

pub(crate) type Key = (Activation, u32);

fn coordinate(owner: classes::FrameSlot) -> Key {
    let activation = match owner.suspension {
        SuspensionId::Async(id) => Activation::Async(id.0),
        SuspensionId::Generator(id) => Activation::Generator(id),
        SuspensionId::AsyncGenerator(id) => Activation::AsyncGenerator(id.0),
    };
    (activation, owner.slot)
}

#[derive(Clone, Copy)]
enum Stage {
    Heritage { scope: ObjectId, opener: u32 },
    Building(ClassBuilder),
}

#[derive(Clone, Copy, PartialEq)]
enum Reverse {
    Scope(ObjectId),
    Constructor(ObjectId),
}

#[derive(Default)]
struct Pair {
    forward: Option<Stage>,
    reverse: Option<Reverse>,
}

#[derive(Default)]
pub(crate) struct Image {
    rows: BTreeMap<Key, Pair>,
    counts: BTreeMap<Activation, u32>,
}

impl Image {
    pub(crate) fn observe(&mut self, key: &PointKey, record: &[u8]) -> Result<bool, StoreError> {
        if ![
            CLASS_BUILDER_PREFIX,
            CLASS_BUILDER_OWNER_PREFIX,
            DERIVED_HERITAGE_PREFIX,
            DERIVED_HERITAGE_OWNER_PREFIX,
        ]
        .iter()
        .any(|prefix| key.key.starts_with(prefix))
        {
            return Ok(false);
        }
        let (key, stage, reverse) = match classes::decode_point(key, record)? {
            Some(Role::Builder { owner, builder }) => {
                (coordinate(owner), Some(Stage::Building(builder)), None)
            }
            Some(Role::Heritage {
                owner,
                scope,
                opener,
            }) => (
                coordinate(owner),
                Some(Stage::Heritage { scope, opener }),
                None,
            ),
            Some(Role::BuilderOwner { constructor, owner }) => (
                coordinate(owner),
                None,
                Some(Reverse::Constructor(constructor)),
            ),
            Some(Role::HeritageOwner { scope, owner }) => {
                (coordinate(owner), None, Some(Reverse::Scope(scope)))
            }
            _ => return Ok(false),
        };
        let pair = self.rows.entry(key).or_default();
        if let Some(stage) = stage {
            if pair.forward.replace(stage).is_some() {
                return Err(corrupt("conflicting class suspension stages"));
            }
            let count = self.counts.entry(key.0).or_default();
            *count = count
                .checked_add(1)
                .ok_or_else(|| corrupt("class slot count overflow"))?;
        }
        if let Some(reverse) = reverse {
            if pair.reverse.replace(reverse).is_some() {
                return Err(corrupt("duplicate reverse class slot owner"));
            }
        }
        Ok(true)
    }

    /// Exact cardinality plus distinct, in-range slot coordinates proves
    /// there is no gap, even if both directions of a slot are missing.
    pub(crate) fn require_count(&self, owner: Activation, count: u32) -> Result<(), StoreError> {
        if self.counts.get(&owner).copied().unwrap_or_default() != count {
            return Err(corrupt("missing or surplus suspended class slots"));
        }
        Ok(())
    }

    pub(crate) fn next_key(&self, after: Option<Key>) -> Option<Key> {
        self.rows
            .range((after.map_or(Unbounded, Excluded), Unbounded))
            .next()
            .map(|(&key, _)| key)
    }

    pub(crate) fn verify(
        &self,
        key: Key,
        expected: ExpectedClass,
        classes: &mut super::Image,
        authority: &authority::Image,
    ) -> Result<(LocalNode, LocalNode), StoreError> {
        let pair = self
            .rows
            .get(&key)
            .ok_or_else(|| corrupt("missing parked class slot"))?;
        if expected.owner != key.0.address(key.1) {
            return Err(corrupt("parked class belongs to another activation"));
        }
        authority.require_object(expected.scope)?;
        let layout = expected.layout;
        let target = match pair
            .forward
            .ok_or_else(|| corrupt("orphan class reverse owner"))?
        {
            Stage::Heritage { scope, opener } => {
                if pair.reverse != Some(Reverse::Scope(scope))
                    || !layout.preformation
                    || layout.next_member != 0
                    || opener != layout.byte_offset
                    || opener >= expected.suspension_offset
                    || scope != expected.scope
                    || !matches!(classes.headers.get(&scope), Some(Object::Ordinary))
                    || classes.private_scopes.contains_key(&scope)
                    || !classes.owned_objects.insert(scope)
                {
                    return Err(corrupt(
                        "parked heritage disagrees with class scope or owner",
                    ));
                }
                if let Some(name) = expected.binding {
                    let wanted = NameCell {
                        mutable: false,
                        initialized: false,
                        value: None,
                    };
                    if classes.names.get(&(scope, name)) != Some(&wanted) {
                        return Err(corrupt("wrong uninitialized heritage name cell"));
                    }
                }
                scope
            }
            Stage::Building(builder) => {
                if pair.reverse != Some(Reverse::Constructor(builder.constructor))
                    || layout.preformation
                    || builder.opener != layout.byte_offset
                    || builder.next_member as usize != layout.next_member
                {
                    return Err(corrupt(
                        "parked class disagrees with verified progress or owner",
                    ));
                }
                let captures = classes.parked_captures(
                    builder,
                    expected.artifact,
                    expected.function,
                    expected.home,
                    expected.global,
                )?;
                if captures != expected.captures.as_slice()
                    || captures.last() != Some(&expected.scope)
                {
                    return Err(corrupt("parked class capture prefix mismatch"));
                }
                classes.accept_parked(builder, expected.suspension_offset)?;
                builder.constructor
            }
        };
        Ok((key.0.node(), LocalNode::Object(target)))
    }
}
