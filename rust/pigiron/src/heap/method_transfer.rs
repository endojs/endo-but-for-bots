//! Explicit logical checkpoint import validates method brands and immutable home edges.

use std::collections::BTreeMap;

use crate::{
    compiler::{ScriptProfile, ScriptProgram},
    store::{PointKey, Space, StoreError, StoreGroup},
    vm::{arrow_this_key, closure_key, transfer_closure_entry, CLOSURE_PREFIX},
};

use super::{
    compartment::CONSTRUCTOR,
    corrupt,
    method_home::{decode_method_home, method_home_key, METHOD_FUNCTION_TAG, METHOD_HOME_PREFIX},
    object_key, Heap, ObjectId,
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
                .map(|function| EntryKind {
                    home: if function.method.is_some() {
                        HomeKind::Method
                    } else if function.inherits_home {
                        HomeKind::Arrow
                    } else {
                        HomeKind::None
                    },
                    generator: function.is_generator,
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
            if key.space != Space::Execution || !profile.has_object_methods() {
                continue;
            }
            if let Some(suffix) = key.key.strip_prefix(CLOSURE_PREFIX) {
                self.validate_closure(points, ObjectId::read(suffix)?, record, profile, view)?;
            }
        }
        Ok(())
    }

    fn validate_closure(
        &self,
        points: &BTreeMap<PointKey, Vec<u8>>,
        closure: ObjectId,
        record: &[u8],
        profile: ScriptProfile,
        view: &mut impl StoreGroup,
    ) -> Result<(), StoreError> {
        let (code, index) = transfer_closure_entry(record)?;
        let kind = *self
            .0
            .get(&code)
            .and_then(|entries| entries.get((index - 1) as usize))
            .ok_or_else(|| corrupt("missing verified closure entry in transfer"))?;
        let metadata = points.get(&object_key(closure, 1)).map(Vec::as_slice);
        if (metadata == Some(&[METHOD_FUNCTION_TAG])) != (kind.home == HomeKind::Method)
            || kind.home == HomeKind::Arrow && metadata != Some(&[4])
        {
            return Err(corrupt(
                "closure entry disagrees with method brand in transfer",
            ));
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
        if home >= closure
            || points.get(&object_key(home, 1)).map(Vec::as_slice) != Some(&[1])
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
