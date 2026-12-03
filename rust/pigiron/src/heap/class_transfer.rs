//! Enumerate all class records only during explicit checkpoint transfer.

mod private;
pub(super) use private::validate_private_guest_value;
use private::PrivateRecords;

use std::{
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};

use pigiron_promise_jobs::ContinuationId;

use super::{
    classes::{
        class_builder_key, class_builder_owner_key, class_constructor_key, decode_class_field_key,
        ClassBuilder, ClassBuilderOwner, ClassConstructor, ClassLifecycle, ClassMember,
        CLASS_BUILDER_OWNER_PREFIX, CLASS_BUILDER_PREFIX, CLASS_CONSTRUCTOR_PREFIX,
        CLASS_ELEMENT_ARROW_PREFIX, CLASS_FIELD_KEY_PREFIX, CLASS_MEMBER_PREFIX,
    },
    continuation::{GeneratorHeader, SuspendedHeader},
    corrupt,
    derived::{
        derived_binding_key, derived_heritage_key, derived_heritage_owner_key, SavedHeritage,
        DERIVED_ARROW_PREFIX, DERIVED_BINDING_PREFIX, DERIVED_HERITAGE_OWNER_PREFIX,
        DERIVED_HERITAGE_PREFIX, DERIVED_SCOPE_TAG,
    },
    object_key, u64_record, ObjectId,
};
use crate::{
    compiler::{ScriptProfile, ScriptProgram},
    store::{PointKey, Space, StoreError, StoreGroup},
    vm::{class_transfer::validate_class_async_frame, closure_key},
};

type Points = BTreeMap<PointKey, Vec<u8>>;
const ASYNC_FRAME: &[u8] = b"script-async-frame/";
const GENERATOR_FRAME: &[u8] = b"script-generator-frame/";

#[derive(Clone, Copy)]
enum ClassPoint {
    Constructor,
    Member,
    Builder,
    BuilderOwner,
    Binding,
    ReceiverArrow,
    Heritage,
    HeritageOwner,
    FieldKey,
    ElementArrow,
}

impl ClassPoint {
    fn recognize(key: &[u8]) -> Option<(Self, &[u8])> {
        [
            (Self::Constructor, CLASS_CONSTRUCTOR_PREFIX),
            (Self::Member, CLASS_MEMBER_PREFIX),
            (Self::Builder, CLASS_BUILDER_PREFIX),
            (Self::BuilderOwner, CLASS_BUILDER_OWNER_PREFIX),
            (Self::Binding, DERIVED_BINDING_PREFIX),
            (Self::ReceiverArrow, DERIVED_ARROW_PREFIX),
            (Self::Heritage, DERIVED_HERITAGE_PREFIX),
            (Self::HeritageOwner, DERIVED_HERITAGE_OWNER_PREFIX),
            (Self::FieldKey, CLASS_FIELD_KEY_PREFIX),
            (Self::ElementArrow, CLASS_ELEMENT_ARROW_PREFIX),
        ]
        .into_iter()
        .find_map(|(family, prefix)| key.strip_prefix(prefix).map(|suffix| (family, suffix)))
    }

    fn requires_derived(self) -> bool {
        matches!(
            self,
            Self::Binding | Self::ReceiverArrow | Self::Heritage | Self::HeritageOwner
        )
    }
}

fn record(points: &Points, key: PointKey) -> Result<&[u8], StoreError> {
    points
        .get(&key)
        .map(Vec::as_slice)
        .ok_or_else(|| corrupt("missing transferred class point"))
}

pub(super) fn allocation_frontier(points: &Points, counter: &[u8]) -> Result<u64, StoreError> {
    Ok(points
        .get(&PointKey {
            space: Space::Allocation,
            key: counter.to_vec(),
        })
        .map(|bytes| u64_record(bytes))
        .transpose()?
        .unwrap_or(0))
}

fn check_object(id: ObjectId, frontier: u64) -> Result<(), StoreError> {
    if u64::from_be_bytes(id.to_bytes()) > frontier {
        return Err(corrupt(
            "transferred class identity exceeds allocation frontier",
        ));
    }
    Ok(())
}

fn frame_slot_offset(
    points: &Points,
    owner: ClassBuilderOwner,
    async_frontier: u64,
    object_frontier: u64,
) -> Result<u32, StoreError> {
    let (prefix, frontier) = if owner.kind == 0 {
        (ASYNC_FRAME, async_frontier)
    } else {
        (GENERATOR_FRAME, object_frontier)
    };
    if owner.id > frontier {
        return Err(corrupt("class frame identity exceeds allocation frontier"));
    }
    let frame = record(
        points,
        PointKey {
            space: Space::Execution,
            key: [prefix, &owner.id.to_be_bytes()].concat(),
        },
    )?;
    let (count, offset) = if owner.kind == 0 {
        let header = SuspendedHeader::decode(frame, true)?;
        (header.class_count, header.await_offset)
    } else {
        let header = GeneratorHeader::decode(frame, true)?;
        (header.class_count, header.offset)
    };
    if count.is_none_or(|count| owner.slot >= count) {
        return Err(corrupt("class builder slot exceeds transferred frame"));
    }
    Ok(offset)
}

fn validate_owner(
    points: &Points,
    constructor: ObjectId,
    owner: ClassBuilderOwner,
    async_frontier: u64,
    object_frontier: u64,
) -> Result<(u32, u32), StoreError> {
    let offset = frame_slot_offset(points, owner, async_frontier, object_frontier)?;
    let slot = ClassBuilder::decode(record(
        points,
        class_builder_key(owner.kind, owner.id, owner.slot),
    )?)?;
    if slot.constructor != constructor {
        return Err(corrupt(
            "class builder owner points to a different constructor",
        ));
    }
    Ok((slot.next_member, offset))
}

pub(crate) fn validate_transfer(
    points: &Points,
    profile: ScriptProfile,
    view: &mut impl StoreGroup,
) -> Result<(), StoreError> {
    let enabled = profile.supports_base_classes();
    let object_frontier = if enabled {
        allocation_frontier(points, b"object")?
    } else {
        0
    };
    let async_frontier = if enabled {
        allocation_frontier(points, b"script-promise")?
    } else {
        0
    };
    let mut cache = BTreeMap::<[u8; 32], Rc<ScriptProgram>>::new();
    let mut class_objects = BTreeSet::new();
    let mut member_sites = BTreeMap::<ObjectId, BTreeSet<u32>>::new();
    let mut suspended = BTreeMap::new();
    let mut elements = ElementRecords::default();
    for (key, bytes) in points {
        elements
            .private
            .observe(points, key, bytes, profile, object_frontier)?;
        if key.space == Space::Heap
            && key.key.first() == Some(&1)
            && bytes.first() == Some(&DERIVED_SCOPE_TAG)
        {
            let scope = ObjectId::read(&key.key[1..])?;
            if !profile.supports_derived_classes() || bytes.as_slice() != [DERIVED_SCOPE_TAG] {
                return Err(corrupt("unavailable derived activation scope"));
            }
            check_object(scope, object_frontier)?;
            record(points, derived_binding_key(scope))?;
        }
        if let Some((family, suffix)) = ClassPoint::recognize(&key.key) {
            if !enabled
                || key.space != Space::Execution
                || family.requires_derived() && !profile.supports_derived_classes()
                || matches!(family, ClassPoint::FieldKey | ClassPoint::ElementArrow)
                    && !profile.supports_public_class_elements()
            {
                return Err(corrupt("unavailable class point in transfer"));
            }
            match family {
                ClassPoint::Constructor => {
                    let id = ObjectId::read(suffix)?;
                    let class = ClassConstructor::decode(bytes)?;
                    check_object(id, object_frontier)?;
                    check_object(class.prototype, object_frontier)?;
                    check_object(class.scope, object_frontier)?;
                    if !class_objects.insert(class.prototype) || !class_objects.insert(class.scope)
                    {
                        return Err(corrupt("transferred class prototype or scope is shared"));
                    }
                    record(points, closure_key(id))?;
                    if profile.supports_public_class_elements() {
                        elements.constructors.insert(id, class);
                    }
                    let owner = points.get(&class_builder_owner_key(id));
                    if owner.is_some() != (class.lifecycle == ClassLifecycle::Building) {
                        return Err(corrupt("class ownership disagrees with lifecycle"));
                    }
                }
                ClassPoint::Member => {
                    let id = ObjectId::read(suffix)?;
                    let member = ClassMember::decode(bytes)?;
                    check_object(id, object_frontier)?;
                    record(points, closure_key(id))?;
                    record(points, class_constructor_key(member.constructor))?;
                    if !member_sites
                        .entry(member.constructor)
                        .or_default()
                        .insert(member.offset)
                    {
                        return Err(corrupt("duplicate transferred class member association"));
                    }
                }
                ClassPoint::Builder => {
                    let owner = ClassBuilderOwner::decode(suffix)?;
                    let slot = ClassBuilder::decode(bytes)?;
                    let reverse = record(points, class_builder_owner_key(slot.constructor))?;
                    if ClassBuilderOwner::decode(reverse)? != owner {
                        return Err(corrupt("orphan or duplicate transferred class builder"));
                    }
                }
                ClassPoint::BuilderOwner => {
                    let id = ObjectId::read(suffix)?;
                    let owner = ClassBuilderOwner::decode(bytes)?;
                    record(points, class_constructor_key(id))?;
                    let progress =
                        validate_owner(points, id, owner, async_frontier, object_frontier)?;
                    suspended.insert(id, progress);
                }
                ClassPoint::Binding => {
                    let scope = ObjectId::read(suffix)?;
                    check_object(scope, object_frontier)?;
                    if record(points, object_key(scope, 1))? != [DERIVED_SCOPE_TAG] {
                        return Err(corrupt("receiver binding on an untagged scope"));
                    }
                    crate::vm::class_transfer::validate_derived_binding_transfer(
                        view, scope, profile, &mut cache,
                    )?;
                }
                ClassPoint::ReceiverArrow => {
                    let arrow = ObjectId::read(suffix)?;
                    check_object(arrow, object_frontier)?;
                    record(points, closure_key(arrow))?;
                    record(points, derived_binding_key(ObjectId::read(bytes)?))?;
                }
                ClassPoint::Heritage => {
                    let owner = ClassBuilderOwner::decode(suffix)?;
                    let slot = SavedHeritage::decode(bytes)?;
                    check_object(slot.scope, object_frontier)?;
                    let offset = frame_slot_offset(points, owner, async_frontier, object_frontier)?;
                    let reverse = record(points, derived_heritage_owner_key(slot.scope))?;
                    if owner != ClassBuilderOwner::decode(reverse)?
                        || slot.opener >= offset
                        || !class_objects.insert(slot.scope)
                        || points.contains_key(&class_builder_key(owner.kind, owner.id, owner.slot))
                    {
                        return Err(corrupt(
                            "inconsistent suspended heritage ownership or stage",
                        ));
                    }
                }
                ClassPoint::FieldKey => {
                    let (owner, offset) = suffix
                        .split_at_checked(8)
                        .ok_or_else(|| corrupt("invalid transferred class field key"))?;
                    let owner = ObjectId::read(owner)?;
                    let offset = u32::from_be_bytes(
                        offset
                            .try_into()
                            .map_err(|_| corrupt("invalid transferred class field offset"))?,
                    );
                    let key_value = decode_class_field_key(bytes, profile)?;
                    super::symbol::validate_value_reference(points, &key_value)?;
                    elements.keys.entry(owner).or_default().insert(offset);
                }
                ClassPoint::ElementArrow => {
                    let arrow = ObjectId::read(suffix)?;
                    let constructor = ObjectId::read(bytes)?;
                    check_object(arrow, object_frontier)?;
                    check_object(constructor, object_frontier)?;
                    record(points, closure_key(arrow))?;
                    record(points, class_constructor_key(constructor))?;
                    // MethodEntries also requires the reverse edge on every eligible closure.
                }
                ClassPoint::HeritageOwner => {
                    let scope = ObjectId::read(suffix)?;
                    let owner = ClassBuilderOwner::decode(bytes)?;
                    let forward =
                        SavedHeritage::decode(record(points, derived_heritage_key(owner))?)?;
                    if forward.scope != scope {
                        return Err(corrupt("orphan suspended heritage owner"));
                    }
                }
            }
        } else if enabled && key.space == Space::Execution {
            if let Some(suffix) = key.key.strip_prefix(ASYNC_FRAME) {
                let id = u64_record(suffix)?;
                if id == 0 || id > async_frontier {
                    return Err(corrupt("invalid transferred async frame identity"));
                }
                let header = SuspendedHeader::decode(bytes, true)?;
                validate_class_async_frame(view, profile, ContinuationId(id), header, &mut cache)?;
            }
        }
    }
    if profile.supports_public_class_elements() {
        return elements.validate(profile, view, &mut cache, &suspended, &member_sites);
    }
    for (id, (next_member, offset)) in suspended {
        let sites = member_sites.get(&id);
        if sites.map_or(0, BTreeSet::len) != next_member as usize
            || sites
                .and_then(BTreeSet::last)
                .is_some_and(|site| *site >= offset)
        {
            return Err(corrupt(
                "transferred member associations disagree with suspended progress",
            ));
        }
    }
    Ok(())
}

/// Only the explicit transfer pass enumerates every constructor and field point.
#[derive(Default)]
struct ElementRecords {
    private: PrivateRecords,
    constructors: BTreeMap<ObjectId, ClassConstructor>,
    keys: BTreeMap<ObjectId, BTreeSet<u32>>,
}

impl ElementRecords {
    fn validate(
        mut self,
        profile: ScriptProfile,
        view: &mut impl StoreGroup,
        cache: &mut BTreeMap<[u8; 32], Rc<ScriptProgram>>,
        suspended: &BTreeMap<ObjectId, (u32, u32)>,
        members: &BTreeMap<ObjectId, BTreeSet<u32>>,
    ) -> Result<(), StoreError> {
        use crate::compiler::Op;
        for (id, class) in self.constructors {
            let program = crate::vm::class_transfer::class_element_program_for_transfer(
                view, id, profile, cache,
            )?;
            let (opener, _) = program
                .class_site_at_offset(class.function, class.opener)
                .ok_or_else(|| corrupt("missing transferred class opener"))?;
            let plan = program
                .class_element_plan(class.function, opener)
                .ok_or_else(|| corrupt("missing verified class element plan"))?;
            if profile.supports_private_class_elements() {
                self.private.validate_class(
                    (id, &class),
                    &program,
                    plan,
                    suspended.get(&id).map(|item| item.0),
                    members.get(&id),
                )?;
            }
            let mut found = self.keys.remove(&id).unwrap_or_default();
            let expected = match class.lifecycle {
                ClassLifecycle::Abandoned => &[][..],
                ClassLifecycle::Complete => plan.computed_fields.as_slice(),
                ClassLifecycle::Building => {
                    let &(next, frame_offset) = suspended
                        .get(&id)
                        .ok_or_else(|| corrupt("missing transferred class formation progress"))?;
                    let prefix = plan
                        .discovery
                        .get(..next as usize)
                        .ok_or_else(|| corrupt("invalid transferred class discovery ordinal"))?;
                    let mut expected_methods = BTreeSet::new();
                    for &site in prefix {
                        let offset = program
                            .class_site_offset(class.function as usize, site)
                            .ok_or_else(|| corrupt("missing transferred class discovery site"))?;
                        let (_, op) = program
                            .class_site_at_offset(class.function, offset)
                            .ok_or_else(|| {
                                corrupt("missing verified class discovery instruction")
                            })?;
                        if offset >= frame_offset {
                            return Err(corrupt("transferred class progress exceeds parked site"));
                        }
                        if matches!(op, Op::ClassMethod { .. } | Op::ClassPrivateMethod { .. }) {
                            expected_methods.insert(offset);
                        }
                    }
                    if !expected_methods
                        .iter()
                        .eq(members.get(&id).into_iter().flatten())
                    {
                        return Err(corrupt("transferred class methods disagree with discovery"));
                    }
                    plan.computed_prefix(next as usize)
                        .ok_or_else(|| corrupt("invalid computed class field prefix"))?
                }
            };
            for &site in expected {
                let offset = program
                    .class_site_offset(class.function as usize, site)
                    .ok_or_else(|| corrupt("missing verified computed class field"))?;
                let (_, op) = program
                    .class_site_at_offset(class.function, offset)
                    .ok_or_else(|| corrupt("invalid verified class field offset"))?;
                if class.lifecycle == ClassLifecycle::Complete
                    && matches!(
                        op,
                        Op::ClassField {
                            is_static: true,
                            ..
                        }
                    )
                {
                    continue;
                }
                if !found.remove(&offset) {
                    return Err(corrupt("missing transferred computed class field key"));
                }
            }
            if !found.is_empty() {
                return Err(corrupt("unexpected transferred computed class field key"));
            }
        }
        self.private.finish()?;
        if !self.keys.is_empty() {
            return Err(corrupt("transferred field key has no class owner"));
        }
        Ok(())
    }
}
