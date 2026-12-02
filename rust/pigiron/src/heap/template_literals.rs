//! Private Realm template sites and their frozen intrinsic Arrays.

use super::{
    object_key,
    property::{self, OwnProperty},
    property_key, Heap, ObjectId, Value,
};
use crate::store::{Change, PointKey, Space, StoreError, StoreGroup};

const SITE_PREFIX: &[u8] = b"script-template-site/";

pub(crate) fn site_key(artifact: &[u8; 32], function: u32, offset: u32) -> PointKey {
    PointKey {
        space: Space::Execution,
        key: [
            SITE_PREFIX,
            artifact,
            &function.to_be_bytes(),
            &offset.to_be_bytes(),
        ]
        .concat(),
    }
}

fn property_changes(
    profile: crate::compiler::ScriptProfile,
    key: PointKey,
    value: &Value,
    enumerable: bool,
    changes: &mut Vec<Change>,
) {
    property::push_own_property(
        profile,
        changes,
        key,
        OwnProperty::encode_data(value, false, enumerable, false),
        enumerable,
    );
}

fn freeze_changes(id: ObjectId) -> [Change; 2] {
    [
        Change::Put(object_key(id, property::ARRAY_LENGTH_PREFIX), vec![1]),
        Change::Put(object_key(id, property::EXTENSIBILITY_PREFIX), vec![1]),
    ]
}

impl<G: StoreGroup> Heap<'_, G> {
    /// Install a final descriptor on a fresh, unexposed Array, without prototype lookups.
    pub(crate) fn write_template_property(
        &mut self,
        id: ObjectId,
        name: &[u16],
        value: &Value,
        enumerable: bool,
    ) -> Result<(), StoreError> {
        let key = property_key(id, name);
        let mut changes = Vec::new();
        self.index_new_property(id, &key, &mut changes)?;
        property_changes(self.script_profile(), key, value, enumerable, &mut changes);
        self.stage(&changes)
    }

    pub(crate) fn freeze_template_array(&mut self, id: ObjectId) -> Result<(), StoreError> {
        self.stage(&freeze_changes(id))
    }
}

#[cfg(feature = "browser-cli")]
mod transfer {
    use std::collections::BTreeMap;

    use super::*;
    use crate::{
        compiler::{ScriptProfile, TemplateSegment},
        heap::{corrupt, object_change, property_index::initial_index, u64_record, Object},
        program_wire::load_artifact,
    };

    fn parse_site_key(key: &[u8]) -> Result<([u8; 32], u32, u32), StoreError> {
        let Some(payload) = key
            .strip_prefix(SITE_PREFIX)
            .and_then(|value| value.first_chunk::<40>())
            .filter(|_| key.len() == SITE_PREFIX.len() + 40)
        else {
            return Err(corrupt("invalid template site key"));
        };
        let digest = payload[..32].try_into().expect("digest width");
        let function = u32::from_be_bytes(payload[32..36].try_into().expect("function width"));
        let offset = u32::from_be_bytes(payload[36..40].try_into().expect("offset width"));
        Ok((digest, function, offset))
    }

    /// Validate canonical descriptors and their index, then count expected keys to detect
    /// points invisible to ownKeys, including orphan descriptors and prototype overrides.
    fn check_array(
        points: &BTreeMap<PointKey, Vec<u8>>,
        profile: ScriptProfile,
        id: ObjectId,
        segments: &[TemplateSegment],
        raw: Option<ObjectId>,
    ) -> Result<usize, StoreError> {
        let mut changes = vec![object_change(id, Object::Array(segments.len() as u32))];
        changes.extend(freeze_changes(id));
        let mut keys = Vec::new();
        for (index, (cooked, source)) in segments.iter().enumerate() {
            let name: Vec<_> = index.to_string().encode_utf16().collect();
            let key = property_key(id, &name);
            let value = if raw.is_some() {
                cooked
                    .as_ref()
                    .map_or(Value::Undefined, |units| Value::String(units.clone()))
            } else {
                Value::String(source.clone())
            };
            property_changes(profile, key.clone(), &value, true, &mut changes);
            keys.push(key);
        }
        if let Some(raw) = raw {
            let name: Vec<_> = "raw".encode_utf16().collect();
            let key = property_key(id, &name);
            property_changes(
                profile,
                key.clone(),
                &Value::Object(raw),
                false,
                &mut changes,
            );
            keys.push(key);
        }
        initial_index(id, &keys, &mut changes);
        for change in &changes {
            let Change::Put(key, expected) = change else {
                unreachable!("fresh template Array only adds points")
            };
            if points.get(key) != Some(expected) {
                return Err(corrupt("invalid template Array record"));
            }
        }
        Ok(changes.len())
    }

    pub(crate) fn validate_transfer(
        points: &BTreeMap<PointKey, Vec<u8>>,
        profile: ScriptProfile,
    ) -> Result<(), StoreError> {
        let mut arrays = BTreeMap::new();
        let mut active_artifact = None;
        for (key, record) in points
            .iter()
            .filter(|(key, _)| key.key.starts_with(SITE_PREFIX))
        {
            if key.space != Space::Execution || !profile.supports_template_literals() {
                return Err(corrupt("template site outside its format or namespace"));
            }
            let (digest, function, offset) = parse_site_key(&key.key)?;
            if active_artifact
                .as_ref()
                .is_none_or(|(previous, _)| *previous != digest)
            {
                let artifact = points
                    .get(&PointKey {
                        space: Space::Code,
                        key: digest.to_vec(),
                    })
                    .ok_or_else(|| corrupt("missing template site artifact"))?;
                let program = load_artifact(artifact)
                    .map_err(|_| corrupt("invalid template site artifact"))?;
                if program.profile() != profile || program.identity() != Some(digest) {
                    return Err(corrupt(
                        "invalid template site artifact identity or profile",
                    ));
                }
                active_artifact = Some((digest, program));
            }
            let (_, program) = active_artifact
                .as_ref()
                .expect("verified template artifact");
            let segments = program
                .template_at_offset(function, offset)
                .ok_or_else(|| corrupt("template site is not a verified TemplateObject"))?;

            let cooked = ObjectId::read(record)?;
            let raw_name: Vec<_> = "raw".encode_utf16().collect();
            let Some(OwnProperty::DataDescriptor {
                value: Value::Object(raw),
                ..
            }) = points
                .get(&property_key(cooked, &raw_name))
                .filter(|record| record.len() == 11)
                .map(|record| OwnProperty::decode(record, profile))
                .transpose()?
            else {
                return Err(corrupt("missing template raw Array"));
            };
            let allocated = points
                .get(&PointKey {
                    space: Space::Allocation,
                    key: b"object".to_vec(),
                })
                .map(|record| u64_record(record))
                .transpose()?
                .unwrap_or(0);
            for (id, raw) in [(cooked, Some(raw)), (raw, None)] {
                if u64::from_be_bytes(id.to_bytes()) > allocated || arrays.contains_key(&id) {
                    return Err(corrupt("invalid or shared template Array identity"));
                }
                arrays.insert(id, check_array(points, profile, id, segments, raw)?);
            }
        }
        if !arrays.is_empty() {
            for key in points.keys().filter(|key| key.space == Space::Heap) {
                if let Some(id) = key
                    .key
                    .get(1..9)
                    .and_then(|bytes| ObjectId::read(bytes).ok())
                {
                    if let Some(remaining) = arrays.get_mut(&id) {
                        *remaining = remaining
                            .checked_sub(1)
                            .ok_or_else(|| corrupt("extra template Array record"))?;
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(feature = "browser-cli")]
pub(crate) use transfer::validate_transfer;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_site_key_uses_exact_digest_and_big_endian_coordinates() {
        let digest = core::array::from_fn(|index| index as u8);
        let key = site_key(&digest, 1, 42);
        assert_eq!(key.space, Space::Execution);
        assert_eq!(key.key.len(), 61);
        assert_eq!(&key.key[..21], b"script-template-site/");
        assert_eq!(&key.key[21..53], &digest);
        assert_eq!(&key.key[53..], &[0, 0, 0, 1, 0, 0, 0, 42]);
    }
}
