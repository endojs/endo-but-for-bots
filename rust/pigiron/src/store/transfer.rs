//! Logical checkpoint interchange for trusted consumers.
//! The consumer enrolls inputs and grants execution and dispatch authority.

use std::collections::{BTreeMap, BTreeSet};

use pigiron_consumer_pin_codec::{
    decode_issued, decode_lineage, decode_pin, decode_pin_key, ISSUED_KEY, LINEAGE_KEY,
};
#[cfg(feature = "browser-cli")]
use serde_json::{json, Value};

#[cfg(feature = "browser-cli")]
use super::browser::{bytes, key, parse_head, string};
use super::{
    corrupt, problem, Change, Head, NextHead, OutboundRecord, Output, PointKey, Publication, Space,
    StoreError, StoreErrorKind, StoreGroup,
};
use crate::{
    heap::{method_transfer::MethodEntries, validate_string_iterator_transfer_point},
    program_wire::{load_for_profile, profile_for_format, ScriptProfile},
    vm::check_live_pin,
};

#[derive(Clone)]
#[cfg_attr(test, derive(Debug, Eq, PartialEq))]
pub(crate) struct HistoryEntry {
    pub(crate) head: Head,
    pub(crate) parent: Option<String>,
}

/// Validated interchange image. The explicit consumer operation may enumerate
/// records. The ordinary store interface never obtains one of these.
#[cfg_attr(test, derive(Debug, Eq, PartialEq))]
pub struct LogicalCheckpoint {
    pub(crate) lineage: String,
    pub(crate) head: Head,
    pub(crate) points: BTreeMap<PointKey, Vec<u8>>,
    pub(crate) history: BTreeMap<String, HistoryEntry>,
    pub(crate) batches: BTreeMap<String, Vec<OutboundRecord>>,
}

#[cfg(feature = "browser-cli")]
fn head_json(head: &Head) -> Value {
    json!({
        "revision": head.revision,
        "formatVersion": head.format_version,
        "frontier": head.frontier,
        "consumer": head.consumer,
    })
}

#[cfg(feature = "browser-cli")]
fn list(value: &Value) -> Result<&[Value], StoreError> {
    value
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| corrupt("expected transfer array"))
}

#[cfg(feature = "browser-cli")]
fn tuple(value: &Value) -> Result<(&Value, &Value), StoreError> {
    let [left, right] = list(value)? else {
        return Err(corrupt("expected transfer pair"));
    };
    Ok((left, right))
}

#[cfg(any(
    feature = "browser-cli",
    all(feature = "native-sqlite", not(target_arch = "wasm32"))
))]
fn transfer_profile(format: &str) -> Result<ScriptProfile, StoreError> {
    profile_for_format(format)
        .filter(|profile| {
            !matches!(
                profile,
                ScriptProfile::Core
                    | ScriptProfile::Promise
                    | ScriptProfile::NumericGlobals66
                    | ScriptProfile::WeakCollections67
                    | ScriptProfile::FinalizationRegistry68
            )
        })
        .ok_or_else(|| {
            problem(
                StoreErrorKind::UnsupportedFormat,
                "fixture requires an async execution format",
            )
        })
}

#[cfg(any(
    feature = "browser-cli",
    all(feature = "native-sqlite", not(target_arch = "wasm32"))
))]
fn check_batch_revision(
    history: &BTreeMap<String, HistoryEntry>,
    revision: &str,
) -> Result<(), StoreError> {
    if !history.contains_key(revision) {
        return Err(corrupt("invalid transfer batch"));
    }
    Ok(())
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
fn check_retained_head_text(head: &Head) -> Result<(), StoreError> {
    if head.revision.is_empty() || head.frontier.is_empty() {
        return Err(corrupt("missing text field"));
    }
    if !super::is_canonical_frontier(&head.frontier) {
        return Err(corrupt("invalid checkpoint frontier"));
    }
    Ok(())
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
            let program = load_for_profile(record, profile)
                .map_err(|error| corrupt(format!("invalid transfer artifact: {error:?}")))?;
            if program.identity().as_ref().map(|digest| digest.as_slice())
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

// Transfer is already a coherent in-memory view. Reuse the runtime's bounded
// heap readers without copying the entire view into a writable store.
struct TransferView<'a> {
    points: &'a BTreeMap<PointKey, Vec<u8>>,
    format: &'a str,
    lineage: Option<[u8; 32]>,
}

impl<'a> TransferView<'a> {
    fn new(
        points: &'a BTreeMap<PointKey, Vec<u8>>,
        format: &'a str,
        enrolled_lineage: &str,
    ) -> Result<Self, StoreError> {
        let lineage = if super::consumer_format(format).is_some() {
            let enrolled = parse_consumer_lineage(enrolled_lineage)?;
            let key = PointKey {
                space: Space::Root,
                key: LINEAGE_KEY.to_vec(),
            };
            let actual = points
                .get(&key)
                .and_then(|bytes| decode_lineage(bytes))
                .ok_or_else(|| corrupt("missing or malformed consumer lineage"))?;
            if actual != enrolled {
                return Err(problem(
                    StoreErrorKind::Conflict,
                    "consumer enrollment does not match lineage",
                ));
            }
            Some(actual)
        } else {
            None
        };
        Ok(Self {
            points,
            format,
            lineage,
        })
    }
}

fn read_only() -> StoreError {
    problem(
        StoreErrorKind::Storage,
        "transfer validation view is read-only",
    )
}

impl StoreGroup for TransferView<'_> {
    fn checkpoint_format(&self) -> &str {
        self.format
    }

    fn consumer_lineage(&self) -> Option<[u8; 32]> {
        self.lineage
    }

    fn fail_group(&mut self) {
        // This read-only view has no writer or unpublished state.
    }

    fn stage_group(&mut self, _: &[Change]) -> Result<(), StoreError> {
        Err(read_only())
    }

    fn begin_delivery(&mut self) -> Result<(), StoreError> {
        Err(read_only())
    }

    fn stage(&mut self, _: &[Change], _: &[Output]) -> Result<(), StoreError> {
        Err(read_only())
    }

    fn read(&mut self, points: &[PointKey]) -> Result<Vec<Option<Vec<u8>>>, StoreError> {
        Ok(points
            .iter()
            .map(|point| self.points.get(point).cloned())
            .collect())
    }

    fn read_bounded(
        &mut self,
        point: &PointKey,
        max_bytes: usize,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        let value = self.points.get(point);
        if value.is_some_and(|value| value.len() > max_bytes) {
            return Err(corrupt("transfer point exceeds its byte limit"));
        }
        Ok(value.cloned())
    }

    fn read_bounded_with(
        &mut self,
        point: &PointKey,
        max_bytes: usize,
        approve: &mut dyn FnMut(&[u8]) -> bool,
    ) -> Result<super::PrecopyRead, StoreError> {
        use super::PrecopyRead;
        match self.points.get(point) {
            None => Ok(PrecopyRead::Missing),
            Some(value) if value.len() > max_bytes => {
                Err(corrupt("transfer point exceeds its byte limit"))
            }
            Some(value) if approve(value) => Ok(PrecopyRead::Present(value.clone())),
            Some(_) => Ok(PrecopyRead::Refused),
        }
    }

    fn finish_delivery(&mut self) -> Result<(), StoreError> {
        Err(read_only())
    }

    fn discard_delivery(&mut self) -> Result<(), StoreError> {
        Err(read_only())
    }

    fn discard(self) -> Result<(), StoreError> {
        Ok(())
    }

    fn commit(self, _: NextHead, _: &[String]) -> Publication {
        Publication::Failed(read_only())
    }
}

fn parse_consumer_lineage(lineage: &str) -> Result<[u8; 32], StoreError> {
    let bytes = lineage.as_bytes();
    if bytes.len() != 64
        || !bytes
            .iter()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(byte))
    {
        return Err(corrupt("consumer lineage must be 64 lowercase hex digits"));
    }
    let digit = |byte| match byte {
        b'0'..=b'9' => byte - b'0',
        _ => byte - b'a' + 10,
    };
    let mut decoded = [0; 32];
    for (out, pair) in decoded.iter_mut().zip(bytes.chunks_exact(2)) {
        *out = (digit(pair[0]) << 4) | digit(pair[1]);
    }
    Ok(decoded)
}

fn validate_transfer_point(
    key: &PointKey,
    record: &[u8],
    profile: ScriptProfile,
) -> Result<(), StoreError> {
    if key.space == Space::Heap
        && matches!(key.key.as_slice(), [1, _, _, _, _, _, _, _, _])
        && record.first() == Some(&crate::heap::CONSTRUCTIBLE_CLOSURE_TAG)
    {
        if !profile.has_promise_methods() || record != [crate::heap::CONSTRUCTIBLE_CLOSURE_TAG] {
            return Err(corrupt(
                "invalid constructible closure metadata in transfer",
            ));
        }
        crate::heap::ObjectId::read(&key.key[1..])?;
    }
    crate::heap::validate_native_error_transfer_point(key, record, profile)?;
    validate_string_iterator_transfer_point(key, record, profile)?;
    crate::heap::validate_boxed_scalar_transfer_point(key, record, profile)?;
    Ok(())
}

fn validate_profile_points(
    points: &BTreeMap<PointKey, Vec<u8>>,
    format: &str,
    enrolled_lineage: &str,
    profile: ScriptProfile,
) -> Result<(), StoreError> {
    for (key, record) in points {
        validate_transfer_point(key, record, profile)?;
        crate::heap::bigint_wrapper::validate_transfer_point(points, key, record, profile)?;
    }
    crate::heap::regexp::validate_points(points, profile, |source, flags| {
        crate::regexp::validate_stored_pattern(profile, source, flags)
    })?;
    crate::heap::arguments::validate_transfer(points, profile)?;
    crate::heap::promise_finally::validate_transfer(points, profile)?;
    let mut view = TransferView::new(points, format, enrolled_lineage)?;
    crate::heap::validate_proxy_transfer(points, profile, &mut view)?;
    crate::heap::promise_combinators::validate_transfer(points, profile, &mut view)?;
    crate::heap::async_from_sync::validate_transfer(points, profile, &mut view)?;
    crate::heap::async_generators::validate_transfer(points, profile, &mut view)?;
    check_artifacts(points, profile)?.validate(points, profile, &mut view)?;
    crate::heap::generator_transfer::validate_transfer(points, profile, &mut view)?;
    crate::heap::class_transfer::validate_transfer(points, profile, &mut view)?;
    crate::heap::template_literals::validate_transfer(points, profile)?;
    crate::heap::for_in::validate_transfer(points, profile)?;
    crate::heap::symbol::validate_transfer(points, profile)?;
    crate::heap::bound_function::validate_transfer(points, profile)?;
    crate::heap::validate_set_transfer(points, profile)?;
    Ok(())
}

impl LogicalCheckpoint {
    /// Validate a complete logical image for SQLite interchange.
    #[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
    pub(crate) fn validate_sqlite_image(&self) -> Result<(), StoreError> {
        // SQLite supplies the enrolled lineage and checks the current head,
        // unique point keys and contiguous batch ordinals. Retained heads
        // inherit the format, and parent IDs come from retained revisions.
        if self.lineage.is_empty() {
            return Err(corrupt("missing text field"));
        }
        let profile = transfer_profile(&self.head.format_version)?;
        for entry in self.history.values() {
            check_retained_head_text(&entry.head)?;
        }
        check_history(&self.head, &self.history)?;
        validate_profile_points(
            &self.points,
            &self.head.format_version,
            &self.lineage,
            profile,
        )?;
        for revision in self.batches.keys() {
            if revision.is_empty() {
                return Err(corrupt("missing text field"));
            }
            check_batch_revision(&self.history, revision)?;
        }
        self.validate_consumer_records(&self.lineage)
    }

    pub(crate) fn validate_consumer_records(
        &self,
        enrolled_lineage: &str,
    ) -> Result<(), StoreError> {
        if self.lineage != enrolled_lineage {
            return Err(problem(
                StoreErrorKind::Conflict,
                "transfer lineage is not authorized",
            ));
        }
        let mut view =
            TransferView::new(&self.points, &self.head.format_version, enrolled_lineage)?;
        let enabled = view.consumer_lineage().is_some();
        let issued = if enabled {
            self.points
                .get(&PointKey {
                    space: Space::Root,
                    key: ISSUED_KEY.to_vec(),
                })
                .map(Vec::as_slice)
                .and_then(decode_issued)
                .ok_or_else(|| corrupt("missing or malformed consumer issuance mark"))?
        } else {
            0
        };

        for (point, value) in &self.points {
            if !point.key.starts_with(b"consumer-invoke-1/") {
                continue;
            }
            if !enabled || point.space != Space::Root {
                return Err(corrupt(
                    "reserved consumer point outside its format or namespace",
                ));
            }
            if matches!(point.key.as_slice(), LINEAGE_KEY | ISSUED_KEY) {
                continue;
            }
            decode_pin_key(&point.key)
                .filter(|serial| serial.get() <= issued)
                .ok_or_else(|| corrupt("invalid consumer pin key or issuance mark"))?;
            let pin = decode_pin(value).ok_or_else(|| corrupt("malformed consumer pin"))?;
            check_live_pin(&mut view, &pin)?;
        }
        Ok(())
    }

    pub(crate) fn validate_generator_export(&self) -> Result<(), StoreError> {
        let profile = profile_for_format(&self.head.format_version)
            .ok_or_else(|| corrupt("unknown transfer checkpoint format"))?;
        if profile.supports_bigint_primitive() {
            check_history(&self.head, &self.history)?;
            return validate_profile_points(
                &self.points,
                &self.head.format_version,
                &self.lineage,
                profile,
            );
        }
        for (key, record) in &self.points {
            crate::heap::bigint_wrapper::validate_transfer_point(
                &self.points,
                key,
                record,
                profile,
            )?;
        }
        let mut view = TransferView::new(&self.points, &self.head.format_version, &self.lineage)?;
        crate::heap::regexp::validate_points(&self.points, profile, |source, flags| {
            crate::regexp::validate_stored_pattern(profile, source, flags)
        })?;
        crate::heap::arguments::validate_transfer(&self.points, profile)?;
        crate::heap::async_from_sync::validate_transfer(&self.points, profile, &mut view)?;
        crate::heap::async_generators::validate_transfer(&self.points, profile, &mut view)?;
        crate::heap::promise_combinators::validate_transfer(&self.points, profile, &mut view)?;
        if profile.supports_generators() {
            check_artifacts(&self.points, profile)?.validate(&self.points, profile, &mut view)?;
        }
        crate::heap::generator_transfer::validate_transfer(&self.points, profile, &mut view)?;
        crate::heap::class_transfer::validate_transfer(&self.points, profile, &mut view)?;
        crate::heap::template_literals::validate_transfer(&self.points, profile)?;
        if profile.supports_generators() {
            crate::heap::for_in::validate_transfer(&self.points, profile)?;
        }
        crate::heap::symbol::validate_transfer(&self.points, profile)?;
        Ok(())
    }

    /// Parse complete lineage and verify compatible canonical artifact bytes.
    #[cfg(feature = "browser-cli")]
    pub fn from_json(image: &Value, enrolled_lineage: &str) -> Result<Self, StoreError> {
        let lineage = string(&image["lineage"])?;
        if lineage != enrolled_lineage {
            return Err(problem(
                StoreErrorKind::Conflict,
                "transfer lineage is not authorized",
            ));
        }
        let head = parse_head(&image["head"])?;
        let profile = transfer_profile(&head.format_version)?;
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
            if points.insert(key, record).is_some() {
                return Err(corrupt("duplicate transfer point"));
            }
        }
        validate_profile_points(&points, &head.format_version, enrolled_lineage, profile)?;
        let mut batches = BTreeMap::new();
        for entry in list(&image["batches"])? {
            let (revision, outputs) = tuple(entry)?;
            let revision = string(revision)?;
            let outputs = list(outputs)?;
            if outputs.is_empty() {
                return Err(corrupt("invalid transfer batch"));
            }
            check_batch_revision(&history, &revision)?;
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
        let checkpoint = Self {
            lineage,
            head,
            points,
            history,
            batches,
        };
        checkpoint.validate_consumer_records(enrolled_lineage)?;
        Ok(checkpoint)
    }

    #[cfg(feature = "browser-cli")]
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

#[cfg(all(test, feature = "browser-cli"))]
mod tests {
    use super::*;
    use crate::store::{
        ARRAY_METHODS_FORMAT, BINDING_PATTERNS_FORMAT, BITWISE_FORMAT, BOUND_FUNCTIONS_FORMAT,
        COALESCING_FORMAT, CONSUMER_MESSAGE_DELIVERY_FORMAT, EXACT_MATH_FORMAT,
        EXPONENTIATION_FORMAT, FOR_IN_FORMAT, GUEST_SYMBOLS_FORMAT, OBJECT_METHODS_FORMAT,
        OBJECT_REST_SPREAD_FORMAT, PROMISE_METHODS_FORMAT, REFLECTION_KEYS_FORMAT, SPREAD_FORMAT,
        STRING_ITERATORS_FORMAT,
    };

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
    fn consumer_lineage_and_issuance_are_required_even_with_no_live_pins() {
        use pigiron_consumer_pin_codec::{encode_issued, encode_lineage, pin_key};
        use std::num::NonZeroU128;

        let lineage = "a7".repeat(32);
        let metadata = json!([
            [[0, LINEAGE_KEY], encode_lineage(&[0xa7; 32]).as_slice()],
            [[0, ISSUED_KEY], encode_issued(12)],
        ]);
        let make_image = |format, points| {
            let mut checkpoint = image(format, points);
            checkpoint["lineage"] = json!(lineage);
            checkpoint
        };
        let valid = make_image(CONSUMER_MESSAGE_DELIVERY_FORMAT, metadata.clone());
        assert!(LogicalCheckpoint::from_json(&valid, &lineage).is_ok());
        assert!(matches!(
            LogicalCheckpoint::from_json(&valid, &"a8".repeat(32)),
            Err(error) if error.kind == StoreErrorKind::Conflict
        ));
        let mut uppercase = valid.clone();
        uppercase["lineage"] = json!(lineage.to_uppercase());
        assert!(matches!(
            LogicalCheckpoint::from_json(&uppercase, &lineage.to_uppercase()),
            Err(error) if error.kind == StoreErrorKind::Corrupt
        ));
        let mut wrong_record = valid.clone();
        wrong_record["points"][0][1][1] = json!(0xa8);
        assert!(matches!(
            LogicalCheckpoint::from_json(&wrong_record, &lineage),
            Err(error) if error.kind == StoreErrorKind::Conflict
        ));
        for points in [
            json!([metadata[0]]),
            json!([metadata[1]]),
            json!([metadata[0], metadata[1], metadata[1]]),
            json!([
                metadata[0],
                metadata[1],
                [[4, ISSUED_KEY], encode_issued(12)]
            ]),
            json!([
                metadata[0],
                metadata[1],
                [[0, b"consumer-invoke-1/future".as_slice()], []]
            ]),
            json!([
                metadata[0],
                metadata[1],
                [[0, pin_key(NonZeroU128::MIN).as_slice()], []]
            ]),
        ] {
            let invalid = make_image(CONSUMER_MESSAGE_DELIVERY_FORMAT, points);
            assert!(matches!(
                LogicalCheckpoint::from_json(&invalid, &lineage),
                Err(error) if error.kind == StoreErrorKind::Corrupt
            ));
        }
        let legacy = make_image(EXPONENTIATION_FORMAT, metadata);
        assert!(matches!(
            LogicalCheckpoint::from_json(&legacy, &lineage),
            Err(error) if error.kind == StoreErrorKind::Corrupt
        ));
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
    fn boxed_scalar_transfer_requires_profile_23_and_canonical_payloads() {
        use crate::store::{BITWISE_FORMAT, BOXED_SCALARS_FORMAT};

        let metadata_key = json!([1, [1, 0, 0, 0, 0, 0, 0, 0, 1]]);
        for valid in [
            json!([0x12, 0]),
            json!([0x13, 0x80, 0, 0, 0, 0, 0, 0, 0]),
            json!([0x13, 0x7f, 0xf8, 0, 0, 0, 0, 0, 0]),
        ] {
            let points = json!([[metadata_key, valid]]);
            let accepted = image(BOXED_SCALARS_FORMAT, points.clone());
            assert_eq!(
                LogicalCheckpoint::from_json(&accepted, "test")
                    .unwrap()
                    .to_json(),
                accepted
            );
            let relabeled = image(BITWISE_FORMAT, points);
            assert!(matches!(
                LogicalCheckpoint::from_json(&relabeled, "test"),
                Err(error) if error.kind == StoreErrorKind::Corrupt
            ));
        }
        for invalid in [
            json!([0x12, 2]),
            json!([0x12]),
            json!([0x13, 0, 0, 0, 0, 0, 0, 0]),
            json!([0x13, 0x7f, 0xf8, 0, 0, 0, 0, 0, 1]),
        ] {
            let points = json!([[metadata_key, invalid]]);
            assert!(matches!(
                LogicalCheckpoint::from_json(&image(BOXED_SCALARS_FORMAT, points), "test"),
                Err(error) if error.kind == StoreErrorKind::Corrupt
            ));
        }
    }

    #[test]
    fn arguments_metadata_transfer_validates_both_profile_36_formats() {
        use crate::store::{
            MemoryStore, ARGUMENTS_OBJECT_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            ARGUMENTS_OBJECT_FORMAT, REFLECT_CALL_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            REFLECT_CALL_FORMAT,
        };
        use pigiron_consumer_pin_codec::{encode_issued, encode_lineage};

        let consumer_lineage = "a7".repeat(32);
        for (current, previous, lineage) in [
            (ARGUMENTS_OBJECT_FORMAT, REFLECT_CALL_FORMAT, "test"),
            (
                ARGUMENTS_OBJECT_CONSUMER_MESSAGE_DELIVERY_FORMAT,
                REFLECT_CALL_CONSUMER_MESSAGE_DELIVERY_FORMAT,
                &consumer_lineage,
            ),
        ] {
            // No execution points reference this object. The configurable
            // length, index and iterator descriptors can all be absent.
            let id = crate::heap::ObjectId::from_bytes(1_u64.to_be_bytes());
            let callee_key = crate::heap::arguments::callee_key(id);
            let profile = crate::compiler::ScriptProfile::ArgumentsObject;
            let callee = crate::heap::arguments::callee_record(profile).unwrap();
            let make_image = |format, record, descriptor: Option<&[u8]>| {
                let mut points = Vec::new();
                if lineage != "test" {
                    points.push(json!([[0, ISSUED_KEY], encode_issued(0)]));
                    points.push(json!([
                        [0, LINEAGE_KEY],
                        encode_lineage(&[0xa7; 32]).as_slice()
                    ]));
                }
                points.push(json!([[1, [1, 0, 0, 0, 0, 0, 0, 0, 1]], record]));
                if let Some(descriptor) = descriptor {
                    points.push(json!([[1, callee_key.key], descriptor]));
                    let mut enumerable = callee_key.key.clone();
                    enumerable[0] = 22;
                    points.push(json!([[1, enumerable], [descriptor[1] & 1]]));
                }
                let mut checkpoint = image(format, json!(points));
                checkpoint["lineage"] = json!(lineage);
                checkpoint
            };
            let valid = make_image(current, vec![0x1d], Some(&callee));
            let checkpoint = LogicalCheckpoint::from_json(&valid, lineage).unwrap();
            let export =
                |checkpoint| MemoryStore::from_checkpoint(checkpoint).export_checkpoint(lineage);
            assert_eq!(export(checkpoint).unwrap().to_json(), valid);

            let mut enumerable = callee.clone();
            enumerable[1] = 1;
            let mut configurable = callee.clone();
            configurable[1] = 2;
            let getter_only = &callee[..3 + usize::from(callee[2])];
            let mut oversized = callee.clone();
            oversized.push(0);
            // A well-formed accessor with a different manifest-native setter.
            let mut wrong_setter = getter_only.to_vec();
            wrong_setter.extend([7, 17]);
            wrong_setter.extend(b"Array.prototype.values");

            for descriptor in [
                None,
                Some(enumerable.as_slice()),
                Some(configurable.as_slice()),
                Some(getter_only),
                Some(oversized.as_slice()),
                Some(wrong_setter.as_slice()),
            ] {
                let invalid = make_image(current, vec![0x1d], descriptor);
                assert!(matches!(
                    LogicalCheckpoint::from_json(&invalid, lineage),
                    Err(error) if error.kind == StoreErrorKind::Corrupt
                        && error.diagnostic == "invalid arguments callee descriptor in transfer"
                ));

                let mut copied = LogicalCheckpoint::from_json(&valid, lineage).unwrap();
                match descriptor {
                    Some(descriptor) => {
                        copied
                            .points
                            .insert(callee_key.clone(), descriptor.to_vec());
                    }
                    None => {
                        copied.points.remove(&callee_key);
                    }
                }
                assert!(matches!(
                    export(copied),
                    Err(error) if error.kind == StoreErrorKind::Corrupt
                        && error.diagnostic == "invalid arguments callee descriptor in transfer"
                ));
            }
            for invalid in [
                make_image(previous, vec![0x1d], Some(&callee)),
                make_image(current, vec![0x1d, 0], Some(&callee)),
                make_image(current, vec![0x1d; 26], Some(&callee)),
            ] {
                assert!(matches!(
                    LogicalCheckpoint::from_json(&invalid, lineage),
                    Err(error) if error.kind == StoreErrorKind::Corrupt
                ));
            }
        }
    }

    #[test]
    fn set_transfer_validation_follows_plain_and_consumer_formats() {
        use crate::store::{
            BOXED_SCALARS_CONSUMER_MESSAGE_DELIVERY_FORMAT, BOXED_SCALARS_FORMAT,
            DURABLE_SET_CONSUMER_MESSAGE_DELIVERY_FORMAT, DURABLE_SET_FORMAT,
        };
        use pigiron_consumer_pin_codec::{encode_issued, encode_lineage};

        let mut set_metadata = vec![0x14];
        set_metadata.extend([0; 24]);
        let points = json!([
            [[1, [1, 0, 0, 0, 0, 0, 0, 0, 1]], set_metadata],
            [[1, [1, 0, 0, 0, 0, 0, 0, 0, 2]], [0x15, 0]],
            [
                [1, [0x1b, 0, 0, 0, 0, 0, 0, 0, 2]],
                [1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]
            ],
        ]);
        let check = |valid, predecessor, points: Value, lineage: &str| {
            let make_image = |format| {
                let mut value = image(format, points.clone());
                value["lineage"] = json!(lineage);
                value
            };
            let checkpoint = make_image(valid);
            assert_eq!(
                LogicalCheckpoint::from_json(&checkpoint, lineage)
                    .unwrap()
                    .to_json(),
                checkpoint
            );
            assert!(matches!(
                LogicalCheckpoint::from_json(&make_image(predecessor), lineage),
                Err(error) if error.kind == StoreErrorKind::Corrupt
            ));
        };
        check(
            DURABLE_SET_FORMAT,
            BOXED_SCALARS_FORMAT,
            points.clone(),
            "test",
        );
        let mut enabled_points = json!([
            [[0, ISSUED_KEY], encode_issued(0)],
            [[0, LINEAGE_KEY], encode_lineage(&[0xa7; 32]).as_slice()],
        ]);
        enabled_points
            .as_array_mut()
            .unwrap()
            .extend(points.as_array().unwrap().iter().cloned());
        check(
            DURABLE_SET_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            BOXED_SCALARS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
            enabled_points,
            &"a7".repeat(32),
        );
    }

    #[test]
    fn predecessor_transfer_rejects_the_template_site_family() {
        use crate::store::PROMISE_COMBINATORS_FORMAT;

        let mut key = b"script-template-site/".to_vec();
        key.extend([0; 40]);
        let checkpoint = image(
            PROMISE_COMBINATORS_FORMAT,
            json!([[[3, key], 1u64.to_be_bytes()]]),
        );
        assert!(matches!(
            LogicalCheckpoint::from_json(&checkpoint, "test"),
            Err(error) if error.kind == StoreErrorKind::Corrupt
        ));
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
