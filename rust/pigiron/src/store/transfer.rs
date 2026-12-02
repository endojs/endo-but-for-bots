//! Logical interchange for the trusted async browser fixture.
//! The consumer enrolls inputs and grants execution and dispatch authority.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use super::browser::{bytes, corrupt, key, parse_head, string};
use super::{
    problem, Head, OutboundRecord, PointKey, Space, StoreError, StoreErrorKind,
    ARRAY_METHODS_FORMAT, ASYNC_FORMAT, BINDINGS_FORMAT, BINDING_PATTERNS_FORMAT, BITWISE_FORMAT,
    BOUND_FUNCTIONS_FORMAT, COALESCING_FORMAT, EXACT_MATH_FORMAT, EXCEPTION_FORMAT,
    EXPONENTIATION_FORMAT, FOR_IN_FORMAT, GUEST_SYMBOLS_FORMAT, ITERATORS_FORMAT,
    MAP_ITERATION_FORMAT, OBJECT_METHODS_FORMAT, OBJECT_REST_SPREAD_FORMAT, PROMISE_METHODS_FORMAT,
    REFLECTION_KEYS_FORMAT, SPREAD_FORMAT, STRING_ITERATORS_FORMAT,
};
use crate::{
    heap::{method_transfer::MethodEntries, validate_string_iterator_transfer_point},
    program_wire::{load_artifact, ScriptProfile},
};

#[derive(Clone)]
pub(super) struct HistoryEntry {
    pub(super) head: Head,
    pub(super) parent: Option<String>,
}

/// Validated interchange image. The explicit consumer operation may enumerate
/// records. The ordinary store interface never obtains one of these.
pub struct LogicalCheckpoint {
    pub(super) lineage: String,
    pub(super) head: Head,
    pub(super) points: BTreeMap<PointKey, Vec<u8>>,
    pub(super) history: BTreeMap<String, HistoryEntry>,
    pub(super) batches: BTreeMap<String, Vec<OutboundRecord>>,
}

fn head_json(head: &Head) -> Value {
    json!({
        "revision": head.revision,
        "formatVersion": head.format_version,
        "frontier": head.frontier,
        "consumer": head.consumer,
    })
}

fn list(value: &Value) -> Result<&[Value], StoreError> {
    value
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| corrupt("expected transfer array"))
}

fn tuple(value: &Value) -> Result<(&Value, &Value), StoreError> {
    let [left, right] = list(value)? else {
        return Err(corrupt("expected transfer pair"));
    };
    Ok((left, right))
}

fn check_history(head: &Head, history: &BTreeMap<String, HistoryEntry>) -> Result<(), StoreError> {
    let Some(leaf) = history.get(&head.revision) else {
        return Err(corrupt("transfer missing its head revision"));
    };
    if &leaf.head != head {
        return Err(corrupt("transfer history does not agree with the head"));
    }
    let mut visited = BTreeSet::new();
    let mut entry = leaf;
    loop {
        if !visited.insert(&entry.head.revision) || entry.head.format_version != head.format_version
        {
            return Err(corrupt("transfer history is cyclic or incompatible"));
        }
        let Some(parent) = &entry.parent else {
            break;
        };
        let next = history
            .get(parent)
            .ok_or_else(|| corrupt("transfer is missing a parent revision"))?;
        let frontier = &entry.head.frontier;
        let previous = &next.head.frontier;
        if (previous.len(), previous) > (frontier.len(), frontier) {
            return Err(corrupt(
                "transfer history moved the input frontier backward",
            ));
        }
        entry = next;
    }
    if visited.len() != history.len() {
        return Err(corrupt("transfer contains unrelated history"));
    }
    Ok(())
}

fn check_artifacts(
    points: &BTreeMap<PointKey, Vec<u8>>,
    profile: ScriptProfile,
) -> Result<MethodEntries, StoreError> {
    let mut methods = MethodEntries::default();
    for (key, record) in points {
        if key.space == Space::Code {
            let program = load_artifact(record)
                .map_err(|error| corrupt(format!("invalid transfer artifact: {error:?}")))?;
            if program.profile() != profile
                || program.identity().as_ref().map(|digest| digest.as_slice())
                    != Some(key.key.as_slice())
            {
                return Err(corrupt(
                    "transfer artifact profile or identity does not match",
                ));
            }
            if profile.has_object_methods() {
                methods.insert(&program)?;
            }
        } else if key.space == Space::Execution {
            let grant = if let Some(grant) = key.key.strip_prefix(b"admit-guest:") {
                if !profile.has_bindings() {
                    return Err(corrupt("guest admission requires the bindings profile"));
                }
                Some(grant)
            } else {
                key.key.strip_prefix(b"admit:")
            };
            let Some(grant) = grant else {
                continue;
            };
            let source = grant
                .get(8..40)
                .filter(|_| grant.len() == 40)
                .ok_or_else(|| corrupt("invalid transfer admission key"))?;
            let artifact = points
                .get(&PointKey {
                    space: Space::Code,
                    key: record.clone(),
                })
                .ok_or_else(|| corrupt("missing transfer admission artifact"))?;
            if artifact.get(24..56) != Some(source) {
                return Err(corrupt("transfer admission source digest does not match"));
            }
        }
    }
    Ok(methods)
}

impl LogicalCheckpoint {
    /// Parse complete lineage and verify compatible canonical artifact bytes.
    pub fn from_json(image: &Value, enrolled_lineage: &str) -> Result<Self, StoreError> {
        let lineage = string(&image["lineage"])?;
        if lineage != enrolled_lineage {
            return Err(problem(
                StoreErrorKind::Conflict,
                "transfer lineage is not authorized",
            ));
        }
        let head = parse_head(&image["head"])?;
        let profile = match head.format_version.as_str() {
            ASYNC_FORMAT => ScriptProfile::Async,
            EXCEPTION_FORMAT => ScriptProfile::Exception,
            BINDINGS_FORMAT => ScriptProfile::Bindings,
            ITERATORS_FORMAT => ScriptProfile::Iterators,
            MAP_ITERATION_FORMAT => ScriptProfile::MapIteration,
            BOUND_FUNCTIONS_FORMAT => ScriptProfile::BoundFunctions,
            SPREAD_FORMAT => ScriptProfile::IterableSpread,
            ARRAY_METHODS_FORMAT => ScriptProfile::ArrayMethods,
            GUEST_SYMBOLS_FORMAT => ScriptProfile::GuestSymbols,
            COALESCING_FORMAT => ScriptProfile::Coalescing,
            EXPONENTIATION_FORMAT => ScriptProfile::Exponentiation,
            BITWISE_FORMAT => ScriptProfile::Bitwise,
            EXACT_MATH_FORMAT => ScriptProfile::ExactMath,
            OBJECT_METHODS_FORMAT => ScriptProfile::ObjectMethods,
            OBJECT_REST_SPREAD_FORMAT => ScriptProfile::ObjectRestSpread,
            REFLECTION_KEYS_FORMAT => ScriptProfile::ReflectionKeys,
            FOR_IN_FORMAT => ScriptProfile::ForIn,
            PROMISE_METHODS_FORMAT => ScriptProfile::PromiseMethods,
            STRING_ITERATORS_FORMAT => ScriptProfile::StringIterators,
            BINDING_PATTERNS_FORMAT => ScriptProfile::BindingPatterns,
            _ => {
                return Err(problem(
                    StoreErrorKind::UnsupportedFormat,
                    "fixture requires an async execution format",
                ))
            }
        };
        let mut history = BTreeMap::new();
        for entry in list(&image["history"])? {
            let head = parse_head(&entry["head"])?;
            let parent = match entry.get("parent") {
                Some(Value::Null) => None,
                Some(value) => Some(string(value)?),
                None => {
                    return Err(corrupt(
                        "transfer history entry is missing its parent field",
                    ))
                }
            };
            if history
                .insert(head.revision.clone(), HistoryEntry { head, parent })
                .is_some()
            {
                return Err(corrupt("duplicate transfer history entry"));
            }
        }
        check_history(&head, &history)?;
        let mut points = BTreeMap::new();
        for entry in list(&image["points"])? {
            let (point, data) = tuple(entry)?;
            let (space, point) = tuple(point)?;
            let space = match space.as_u64() {
                Some(0) => Space::Root,
                Some(1) => Space::Heap,
                Some(2) => Space::Code,
                Some(3) => Space::Execution,
                Some(4) => Space::Allocation,
                _ => return Err(corrupt("invalid transfer point namespace")),
            };
            let key = PointKey {
                space,
                key: bytes(point)?,
            };
            let record = bytes(data)?;
            if key.space == Space::Heap
                && matches!(key.key.as_slice(), [1, _, _, _, _, _, _, _, _])
                && record.first() == Some(&crate::heap::CONSTRUCTIBLE_CLOSURE_TAG)
            {
                if !profile.has_promise_methods()
                    || record != [crate::heap::CONSTRUCTIBLE_CLOSURE_TAG]
                {
                    return Err(corrupt(
                        "invalid constructible closure metadata in transfer",
                    ));
                }
                crate::heap::ObjectId::read(&key.key[1..])?;
            }
            validate_string_iterator_transfer_point(&key, &record, profile)?;
            if points.insert(key, record).is_some() {
                return Err(corrupt("duplicate transfer point"));
            }
        }
        crate::heap::promise_finally::validate_transfer(&points, profile)?;
        check_artifacts(&points, profile)?.validate(&points, profile)?;
        crate::heap::for_in::validate_transfer(&points, profile)?;
        crate::heap::symbol::validate_transfer(&points, profile)?;
        crate::heap::bound_function::validate_transfer(&points, profile)?;
        let mut batches = BTreeMap::new();
        for entry in list(&image["batches"])? {
            let (revision, outputs) = tuple(entry)?;
            let revision = string(revision)?;
            let outputs = list(outputs)?;
            if !history.contains_key(&revision) || outputs.is_empty() {
                return Err(corrupt("invalid transfer batch"));
            }
            let records = outputs
                .iter()
                .enumerate()
                .map(|(index, output)| {
                    Ok(OutboundRecord {
                        revision: revision.clone(),
                        ordinal: index as u64,
                        tag: output["tag"]
                            .as_u64()
                            .and_then(|tag| u32::try_from(tag).ok())
                            .ok_or_else(|| corrupt("invalid transfer output tag"))?,
                        payload: bytes(&output["payload"])?,
                    })
                })
                .collect::<Result<Vec<_>, _>>()?;
            if batches.insert(revision, records).is_some() {
                return Err(corrupt("duplicate transfer batch"));
            }
        }
        Ok(Self {
            lineage,
            head,
            points,
            history,
            batches,
        })
    }

    pub fn to_json(&self) -> Value {
        let history: Vec<_> = self
            .history
            .values()
            .map(|entry| json!({ "head": head_json(&entry.head), "parent": entry.parent }))
            .collect();
        let points: Vec<_> = self
            .points
            .iter()
            .map(|(point, value)| json!([key(point), value]))
            .collect();
        let batches: Vec<_> = self
            .batches
            .iter()
            .map(|(revision, records)| {
                let outputs: Vec<_> = records
                    .iter()
                    .map(|record| json!({ "tag": record.tag, "payload": record.payload }))
                    .collect();
                json!([revision, outputs])
            })
            .collect();
        json!({
            "lineage": self.lineage, "head": head_json(&self.head),
            "history": history, "points": points, "batches": batches,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(format: &str, points: Value) -> Value {
        let head = json!({
            "revision": "first", "formatVersion": format,
            "frontier": "0", "consumer": [],
        });
        json!({
            "lineage": "test", "head": head,
            "history": [{ "head": head, "parent": null }],
            "points": points, "batches": [],
        })
    }

    #[test]
    fn promise_capture_references_follow_the_transferred_profile() {
        let mut key = b"script-promise-value/".to_vec();
        key.extend(1u64.to_be_bytes());
        for (name, introduced) in [
            ("Promise.prototype.then", ScriptProfile::Bindings),
            ("Promise.prototype.catch", ScriptProfile::PromiseMethods),
            ("Promise.prototype.finally", ScriptProfile::PromiseMethods),
            ("Object.getOwnPropertyNames", ScriptProfile::ReflectionKeys),
            (
                "Object.getOwnPropertySymbols",
                ScriptProfile::ReflectionKeys,
            ),
        ] {
            let mut value = vec![7, 17];
            value.extend(name.as_bytes());
            let points = json!([[[3, key], value]]);
            for (format, profile) in [
                (STRING_ITERATORS_FORMAT, ScriptProfile::StringIterators),
                (PROMISE_METHODS_FORMAT, ScriptProfile::PromiseMethods),
                (FOR_IN_FORMAT, ScriptProfile::ForIn),
                (REFLECTION_KEYS_FORMAT, ScriptProfile::ReflectionKeys),
                (BOUND_FUNCTIONS_FORMAT, ScriptProfile::BoundFunctions),
                (SPREAD_FORMAT, ScriptProfile::IterableSpread),
                (OBJECT_REST_SPREAD_FORMAT, ScriptProfile::ObjectRestSpread),
                (OBJECT_METHODS_FORMAT, ScriptProfile::ObjectMethods),
                (EXACT_MATH_FORMAT, ScriptProfile::ExactMath),
                (ARRAY_METHODS_FORMAT, ScriptProfile::ArrayMethods),
                (GUEST_SYMBOLS_FORMAT, ScriptProfile::GuestSymbols),
                (COALESCING_FORMAT, ScriptProfile::Coalescing),
                (EXPONENTIATION_FORMAT, ScriptProfile::Exponentiation),
                (BITWISE_FORMAT, ScriptProfile::Bitwise),
            ] {
                let available = profile as u8 >= introduced as u8;
                let checkpoint = image(format, points.clone());
                let imported = LogicalCheckpoint::from_json(&checkpoint, "test");
                if available {
                    assert_eq!(imported.unwrap().to_json(), checkpoint);
                } else {
                    assert!(
                        matches!(imported, Err(error) if error.kind == StoreErrorKind::Corrupt)
                    );
                }
            }
        }
    }

    #[test]
    fn string_iterator_points_require_format_nine() {
        for point in [
            json!([[1, [1, 0, 0, 0, 0, 0, 0, 0, 1]], [12]]),
            json!([
                [1, [20, 0, 0, 0, 0, 0, 0, 0, 1]],
                [1, 0, 0, 0, 1, 0, 0, 0, 0]
            ]),
            json!([[1, [21, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0]], [0xd8, 0]]),
        ] {
            let points = json!([point]);
            let old = image(BINDING_PATTERNS_FORMAT, points.clone());
            assert!(
                matches!(LogicalCheckpoint::from_json(&old, "test"), Err(error) if error.kind == StoreErrorKind::Corrupt)
            );
            let new = image(STRING_ITERATORS_FORMAT, points);
            assert_eq!(
                LogicalCheckpoint::from_json(&new, "test")
                    .unwrap()
                    .to_json(),
                new
            );
        }
    }

    #[test]
    fn string_iterator_transfer_rejects_invalid_records() {
        for point in [
            json!([[1, [1, 0, 0, 0, 0, 0, 0, 0, 1]], [12, 0]]),
            json!([
                [1, [20, 0, 0, 0, 0, 0, 0, 0, 1]],
                [1, 0, 0, 0, 1, 0, 0, 0, 2]
            ]),
            json!([[1, [21, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0]], [0xd8]]),
            json!([[1, [21, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 1, 0]], [0xd8, 0]]),
        ] {
            let invalid = image(STRING_ITERATORS_FORMAT, json!([point]));
            assert!(
                matches!(LogicalCheckpoint::from_json(&invalid, "test"), Err(error) if error.kind == StoreErrorKind::Corrupt)
            );
        }

        let extension = image(BINDING_PATTERNS_FORMAT, json!([[[1, [22]], [12]]]));
        assert!(LogicalCheckpoint::from_json(&extension, "test").is_ok());
    }
}
