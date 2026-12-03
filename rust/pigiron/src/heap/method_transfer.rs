//! Explicit logical checkpoint import validates method brands and immutable home edges.

use std::{collections::BTreeMap, rc::Rc};

use crate::{
    compiler::{ClassRole, ScriptProfile, ScriptProgram},
    store::{PointKey, Space, StoreError, StoreGroup},
    vm::{
        arrow_this_key, class_transfer::validate_class_closure, closure_key,
        transfer_closure_entry, CLOSURE_PREFIX,
    },
};

use super::{
    arrow_new_target::{arrow_new_target_key, decode_arrow_new_target, ARROW_NEW_TARGET_PREFIX},
    class_transfer::allocation_frontier,
    classes::{class_constructor_key, class_element_arrow_key, class_member_key},
    compartment::CONSTRUCTOR,
    corrupt,
    derived::derived_arrow_key,
    method_home::{decode_method_home, method_home_key, METHOD_FUNCTION_TAG, METHOD_HOME_PREFIX},
    object_key, Heap, ObjectId, CONSTRUCTIBLE_CLOSURE_TAG,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum HomeKind {
    None,
    Method,
    Arrow,
}

#[derive(Clone, Copy)]
struct EntryKind {
    home: HomeKind,
    generator: bool,
    class_role: Option<ClassRole>,
    captures_new_target: bool,
    captures_derived_receiver: bool,
    synthetic_arrow_home: bool,
    private_captures: bool,
}

/// Retain only the flags needed to validate closures after the artifact pass.
#[derive(Default)]
pub(crate) struct MethodEntries(BTreeMap<[u8; 32], Vec<EntryKind>>);

impl MethodEntries {
    pub(crate) fn insert(&mut self, program: &ScriptProgram) -> Result<(), StoreError> {
        let identity = program
            .identity()
            .ok_or_else(|| corrupt("missing method artifact identity"))?;
        self.0.insert(
            identity,
            program
                .functions()
                .iter()
                .enumerate()
                .map(|(index, function)| EntryKind {
                    private_captures: program.private_captures(index as u32 + 1).next().is_some(),
                    synthetic_arrow_home: program.class_arrow_home(index as u32 + 1).is_some(),
                    home: if function.method.is_some() {
                        HomeKind::Method
                    } else if function.inherits_home {
                        HomeKind::Arrow
                    } else {
                        HomeKind::None
                    },
                    generator: function.is_generator,
                    class_role: function.class_role,
                    captures_new_target: function.captures_new_target,
                    captures_derived_receiver: function.captures_derived_receiver,
                })
                .collect(),
        );
        Ok(())
    }

    pub(crate) fn validate(
        &self,
        points: &BTreeMap<PointKey, Vec<u8>>,
        profile: ScriptProfile,
        view: &mut impl StoreGroup,
    ) -> Result<(), StoreError> {
        let frontier = if profile.supports_base_classes() {
            allocation_frontier(points, b"object")?
        } else {
            0
        };
        let mut class_code = BTreeMap::new();
        for (key, record) in points {
            if key.space == Space::Heap
                && key.key.first() == Some(&1)
                && record.first() == Some(&METHOD_FUNCTION_TAG)
            {
                let id = ObjectId::read(&key.key[1..])?;
                if !profile.has_object_methods()
                    || record != &[METHOD_FUNCTION_TAG]
                    || !points.contains_key(&closure_key(id))
                {
                    return Err(corrupt("unavailable or unowned method brand in transfer"));
                }
            }
            if let Some(suffix) = key.key.strip_prefix(METHOD_HOME_PREFIX) {
                let id = ObjectId::read(suffix)?;
                if key.space != Space::Execution
                    || !profile.has_object_methods()
                    || !points.contains_key(&closure_key(id))
                {
                    return Err(corrupt("unowned method home in transfer"));
                }
            }
            if let Some(suffix) = key.key.strip_prefix(ARROW_NEW_TARGET_PREFIX) {
                let id = ObjectId::read(suffix)?;
                if key.space != Space::Execution
                    || !profile.supports_new_target()
                    || u64::from_be_bytes(id.to_bytes()) > frontier
                    || !points.contains_key(&closure_key(id))
                {
                    return Err(corrupt("unowned lexical new.target in transfer"));
                }
            }
            if key.space != Space::Execution || !profile.has_object_methods() {
                continue;
            }
            if let Some(suffix) = key.key.strip_prefix(CLOSURE_PREFIX) {
                self.validate_closure(
                    points,
                    (ObjectId::read(suffix)?, record),
                    profile,
                    view,
                    frontier,
                    &mut class_code,
                )?;
            }
        }
        Ok(())
    }

    fn validate_closure(
        &self,
        points: &BTreeMap<PointKey, Vec<u8>>,
        (closure, record): (ObjectId, &[u8]),
        profile: ScriptProfile,
        view: &mut impl StoreGroup,
        frontier: u64,
        class_code: &mut BTreeMap<[u8; 32], Rc<ScriptProgram>>,
    ) -> Result<(), StoreError> {
        let (code, index, home_compartment) = transfer_closure_entry(record)?;
        let kind = *self
            .0
            .get(&code)
            .and_then(|entries| entries.get((index - 1) as usize))
            .ok_or_else(|| corrupt("missing verified closure entry in transfer"))?;
        let metadata = points.get(&object_key(closure, 1)).map(Vec::as_slice);
        if matches!(
            kind.class_role,
            Some(ClassRole::FieldInitializer | ClassRole::StaticBlock)
        ) {
            return Err(corrupt("private class element entry exposed as a closure"));
        }
        if kind.private_captures {
            crate::vm::class_transfer::validate_private_closure_transfer(
                view, profile, closure, class_code,
            )?;
        }
        if profile.supports_public_class_elements() {
            if points.contains_key(&class_element_arrow_key(closure)) != kind.synthetic_arrow_home {
                return Err(corrupt(
                    "transferred arrow differs from its synthetic home role",
                ));
            }
            if kind.synthetic_arrow_home {
                crate::vm::class_transfer::validate_class_element_arrow_transfer(
                    view, closure, profile, class_code,
                )?;
            }
        }
        if profile.supports_new_target() {
            super::generator_transfer::validate_home_admission(
                points,
                view,
                home_compartment,
                code,
            )?;
            let capture = points.get(&arrow_new_target_key(closure));
            if capture.is_some() != kind.captures_new_target {
                return Err(corrupt(
                    "closure capture differs from its verified new.target flag",
                ));
            }
            if let Some(record) = capture {
                if let super::Value::Object(target) = decode_arrow_new_target(record, profile)? {
                    if u64::from_be_bytes(target.to_bytes()) > frontier {
                        return Err(corrupt("new.target exceeds the object allocation frontier"));
                    }
                }
                crate::vm::validate_new_target_transfer(view, closure, profile, class_code)?;
            }
        }
        if (metadata == Some(&[METHOD_FUNCTION_TAG])) != (kind.home == HomeKind::Method)
            || kind.home == HomeKind::Arrow && metadata != Some(&[4])
        {
            return Err(corrupt(
                "closure entry disagrees with method brand in transfer",
            ));
        }
        if profile.supports_derived_classes() {
            let captured = points.contains_key(&derived_arrow_key(closure));
            if captured != kind.captures_derived_receiver {
                return Err(corrupt("receiver capture differs from verified arrow flag"));
            }
            if captured {
                if points.contains_key(&arrow_this_key(closure)) {
                    return Err(corrupt("derived arrow has an independent receiver"));
                }
                crate::vm::class_transfer::validate_derived_arrow_transfer(
                    view, closure, profile, class_code,
                )?;
            }
        }
        if kind.generator {
            let expected = if kind.home == HomeKind::Method {
                METHOD_FUNCTION_TAG
            } else {
                4
            };
            if metadata != Some(&[expected])
                || points.contains_key(&arrow_this_key(closure))
                || points.contains_key(&object_key(closure, CONSTRUCTOR))
            {
                return Err(corrupt("inconsistent generator closure brand in transfer"));
            }
            validate_explicit_generator_prototype(points, profile, view, closure)?;
        }
        if profile.supports_base_classes() {
            let constructor = matches!(
                kind.class_role,
                Some(
                    ClassRole::ExplicitConstructor
                        | ClassRole::DefaultConstructor
                        | ClassRole::ExplicitDerivedConstructor
                        | ClassRole::DefaultDerivedConstructor
                )
            );
            let member = kind.class_role == Some(ClassRole::Member);
            if points.contains_key(&class_constructor_key(closure)) != constructor
                || points.contains_key(&class_member_key(closure)) != member
            {
                return Err(corrupt(
                    "transferred class role disagrees with its companion",
                ));
            }
            if let Some(role) = kind.class_role {
                if points.contains_key(&arrow_this_key(closure))
                    || points.contains_key(&object_key(closure, CONSTRUCTOR))
                {
                    return Err(corrupt("unexpected callable marker on class closure"));
                }
                return validate_class_closure(view, profile, closure, role, frontier, class_code);
            }
        }
        let record = points.get(&method_home_key(closure));
        if kind.home == HomeKind::None {
            return if record.is_none() {
                Ok(())
            } else {
                Err(corrupt("unexpected home on ordinary closure"))
            };
        }
        let home =
            decode_method_home(record.ok_or_else(|| corrupt("missing transferred method home"))?)?;
        let home_kind = points.get(&object_key(home, 1)).map(Vec::as_slice);
        let class_arrow = profile.supports_base_classes()
            && kind.home == HomeKind::Arrow
            && home_kind == Some(&[CONSTRUCTIBLE_CLOSURE_TAG])
            && points.contains_key(&class_constructor_key(home));
        if home >= closure
            || home_kind != Some(&[1]) && !class_arrow
            || points.contains_key(&object_key(closure, CONSTRUCTOR))
        {
            return Err(corrupt("invalid transferred home or constructor marker"));
        }
        Ok(())
    }
}

pub(super) fn validate_explicit_generator_prototype(
    points: &BTreeMap<PointKey, Vec<u8>>,
    profile: ScriptProfile,
    view: &mut impl StoreGroup,
    object: ObjectId,
) -> Result<(), StoreError> {
    let prototype = Heap::new(view)
        .prototype_override(object)?
        .ok_or_else(|| corrupt("missing explicit generator prototype in transfer"))?;
    super::for_in::validate_transfer_object(points, &prototype, profile)
}
