//! Immutable home identity paired with a verified method or lexical arrow.

use crate::store::{PointKey, Space, StoreError, StoreGroup};

use super::{corrupt, Heap, Object, ObjectId};

pub(crate) const METHOD_FUNCTION_TAG: u8 = 0x10;
pub(crate) const METHOD_HOME_PREFIX: &[u8] = b"script-method-home/";

pub(crate) fn method_home_key(id: ObjectId) -> PointKey {
    PointKey {
        space: Space::Execution,
        key: [METHOD_HOME_PREFIX, &id.to_bytes()].concat(),
    }
}

pub(crate) fn decode_method_home(record: &[u8]) -> Result<ObjectId, StoreError> {
    ObjectId::read(record)
}

impl<G: StoreGroup> Heap<'_, G> {
    pub(crate) fn allocate_method_function(&mut self) -> Result<ObjectId, StoreError> {
        if !self.script_profile().has_object_methods() {
            return Err(corrupt("method function requires checkpoint format 16"));
        }
        self.allocate_object(Object::MethodFunction)
    }

    pub(crate) fn is_method_function(&mut self, id: ObjectId) -> Result<bool, StoreError> {
        Ok(matches!(self.object(id)?, Object::MethodFunction))
    }

    pub(crate) fn is_plain_function(&mut self, id: ObjectId) -> Result<bool, StoreError> {
        Ok(matches!(self.object(id)?, Object::Function))
    }

    pub(crate) fn read_method_home(&mut self, id: ObjectId) -> Result<ObjectId, StoreError> {
        self.read_homed_object(id, false)
    }

    pub(crate) fn read_homed_object(
        &mut self,
        id: ObjectId,
        allow_constructor: bool,
    ) -> Result<ObjectId, StoreError> {
        let home = self.read_method_home_identity(id)?;
        if home >= id
            || !match self.object(home)? {
                Object::Ordinary => true,
                Object::ConstructibleClosure => {
                    allow_constructor && self.script_profile().supports_base_classes()
                }
                _ => false,
            }
        {
            return Err(corrupt("invalid method home identity"));
        }
        Ok(home)
    }

    // Class callers check the exact home against its separately validated companion.
    pub(crate) fn read_method_home_identity(
        &mut self,
        id: ObjectId,
    ) -> Result<ObjectId, StoreError> {
        let record = self
            .group
            .read_bounded(&method_home_key(id), 8)?
            .ok_or_else(|| corrupt("missing method home"))?;
        decode_method_home(&record)
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        compiler::ScriptProfile,
        heap::{object_key, test_trace::Traced},
        program_wire::{compile_artifact_for_profile, install_for_profile},
        store::{Change, MemoryStore, Store},
        vm::{create_object_methods_compartment, run_delivery, DeliveryProgress},
    };

    use super::*;

    #[test]
    fn method_call_reads_one_home_point_and_construct_rejection_reads_none() {
        const PREPARE: &str = "
            let current = function () { return 11; };
            const home = { method() { return 11; } };
        ";
        const SWITCH: &str = "current = home.method;";
        const CALL: &str = "current();";
        const CONSTRUCT: &str = "new current();";

        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        create_object_methods_compartment(&mut group, 1, &[]).unwrap();
        for source in [PREPARE, SWITCH, CALL, CONSTRUCT] {
            let artifact =
                compile_artifact_for_profile(source, ScriptProfile::ObjectMethods).unwrap();
            install_for_profile(&mut group, 1, &artifact, ScriptProfile::ObjectMethods).unwrap();
        }
        let mut group = Traced::new(group);
        let run = |group: &mut Traced<_>, source| {
            let progress = run_delivery(group, 1, source, 20_000).unwrap();
            let DeliveryProgress::Quiescent { fuel } = progress else {
                panic!("{progress:?}");
            };
            fuel.consumed
        };
        run(&mut group, PREPARE);
        let (home_key, home) = group
            .writes
            .iter()
            .flatten()
            .find_map(|change| match change {
                Change::Put(key, record) if key.key.starts_with(METHOD_HOME_PREFIX) => {
                    Some((key.clone(), decode_method_home(record).unwrap()))
                }
                _ => None,
            })
            .expect("method home was stored");
        let method = ObjectId::read(&home_key.key[METHOD_HOME_PREFIX.len()..]).unwrap();
        assert!(home < method);
        assert_eq!(
            group.read_bounded(&object_key(method, 1), 1).unwrap(),
            Some(vec![METHOD_FUNCTION_TAG])
        );

        group.reset();
        let ordinary_work = run(&mut group, CALL);
        assert!(group.reads.iter().all(|(key, _)| key != &home_key));
        run(&mut group, SWITCH);
        group.reset();

        assert_eq!(run(&mut group, CALL), ordinary_work + 1);
        let homes: Vec<_> = group
            .reads
            .iter()
            .filter(|(key, _)| key == &home_key)
            .cloned()
            .collect();
        assert_eq!(homes, [(home_key.clone(), 8)]);

        group.reset();
        run(&mut group, CONSTRUCT);
        assert!(group
            .reads
            .iter()
            .all(|(key, _)| key != &home_key && !key.key.starts_with(b"script-closure/")));
    }
}
