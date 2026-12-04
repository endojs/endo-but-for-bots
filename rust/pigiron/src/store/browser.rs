//! Safe Rust transport for the trusted browser harness.
//! A WASI read can suspend on an IndexedDB transaction while this stack and
//! its private checkpoint group stay live.
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::io::{self, BufRead, Read, Write};

use serde_json::{json, Value};

use super::{
    add_frontier, bounded_artifact_len, consumer_format, corrupt, incompatible_format,
    is_canonical_frontier, problem, selected_format, validate_artifact_key, Change, Checkpoint,
    ConsumerEnrollment, Head, NextHead, OutboundRecord, Output, PointKey, PrecopyPoint,
    PrecopyRead, Publication, Reconciliation, Store, StoreError, StoreErrorKind, StoreGroup,
    AGGREGATE_ERROR_CONSUMER_MESSAGE_DELIVERY_FORMAT, AGGREGATE_ERROR_FORMAT,
    ARGUMENTS_OBJECT_CONSUMER_MESSAGE_DELIVERY_FORMAT, ARGUMENTS_OBJECT_FORMAT,
    ARRAY_METHODS_FORMAT, ASSIGNMENT_PATTERNS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    ASSIGNMENT_PATTERNS_FORMAT, ASYNC_FORMAT, ASYNC_GENERATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    ASYNC_GENERATORS_FORMAT, ASYNC_ITERATION_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    ASYNC_ITERATION_FORMAT, BASE_CLASSES_CONSUMER_MESSAGE_DELIVERY_FORMAT, BASE_CLASSES_FORMAT,
    BINDINGS_FORMAT, BINDING_PATTERNS_FORMAT, BITWISE_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    BITWISE_FORMAT, BOUND_FUNCTIONS_FORMAT, BOXED_SCALARS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    BOXED_SCALARS_FORMAT, COALESCING_FORMAT, CONSUMER_MESSAGE_DELIVERY_FORMAT,
    DERIVED_CLASSES_CONSUMER_MESSAGE_DELIVERY_FORMAT, DERIVED_CLASSES_FORMAT,
    DURABLE_SET_CONSUMER_MESSAGE_DELIVERY_FORMAT, DURABLE_SET_FORMAT, EXACT_MATH_FORMAT,
    EXCEPTION_FORMAT, EXPONENTIATION_FORMAT, FORMAT, FOR_IN_FORMAT,
    GENERATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT, GENERATORS_FORMAT, GUEST_SYMBOLS_FORMAT,
    ITERATORS_FORMAT, LARGE_BYTE_VIEWS_CONSUMER_MESSAGE_DELIVERY_FORMAT, LARGE_BYTE_VIEWS_FORMAT,
    MAP_ITERATION_FORMAT, NATIVE_ERRORS_CONSUMER_MESSAGE_DELIVERY_FORMAT, NATIVE_ERRORS_FORMAT,
    NEW_TARGET_CONSUMER_MESSAGE_DELIVERY_FORMAT, NEW_TARGET_FORMAT, OBJECT_METHODS_FORMAT,
    OBJECT_REST_SPREAD_FORMAT,
    OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT_FORMAT,
    PRIVATE_CLASS_ELEMENTS_CONSUMER_MESSAGE_DELIVERY_FORMAT, PRIVATE_CLASS_ELEMENTS_FORMAT,
    PROMISE_COMBINATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT, PROMISE_COMBINATORS_FORMAT,
    PROMISE_FORMAT, PROMISE_METHODS_FORMAT, PUBLIC_CLASS_ELEMENTS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    PUBLIC_CLASS_ELEMENTS_FORMAT, REFLECTION_KEYS_FORMAT,
    REFLECT_CALL_CONSUMER_MESSAGE_DELIVERY_FORMAT, REFLECT_CALL_FORMAT,
    REGEXP_CONSUMER_MESSAGE_DELIVERY_FORMAT, REGEXP_FORMAT,
    SET_COMPOSITION_CONSUMER_MESSAGE_DELIVERY_FORMAT, SET_COMPOSITION_FORMAT, SPREAD_FORMAT,
    STRING_ITERATORS_FORMAT, TEMPLATE_LITERALS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    TEMPLATE_LITERALS_FORMAT, UINT8ARRAY_ITERATION_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    UINT8ARRAY_ITERATION_FORMAT,
};

const FRAME_LIMIT: u64 = 64 * 1024 * 1024;

pub fn read_frame() -> Result<Value, StoreError> {
    let mut frame = Vec::new();
    io::stdin()
        .lock()
        .take(FRAME_LIMIT)
        .read_until(b'\n', &mut frame)
        .map_err(|error| transport(error.to_string()))?;
    if frame.last() != Some(&b'\n') {
        return Err(transport("missing frame terminator or oversized frame"));
    }
    serde_json::from_slice(&frame).map_err(|error| corrupt(error.to_string()))
}

pub fn write_frame(value: &Value) -> Result<(), StoreError> {
    let mut stdout = io::stdout().lock();
    serde_json::to_writer(&mut stdout, value).map_err(|error| transport(error.to_string()))?;
    stdout
        .write_all(b"\n")
        .and_then(|()| stdout.flush())
        .map_err(|error| transport(error.to_string()))
}

fn transport(message: impl Into<String>) -> StoreError {
    problem(StoreErrorKind::Storage, message)
}

fn status(response: &Value) -> &str {
    response["status"].as_str().unwrap_or_default()
}

fn outcome_error(response: &Value) -> StoreError {
    let kind = match status(response) {
        "stale" => StoreErrorKind::Stale,
        "conflict" => StoreErrorKind::Conflict,
        "contention" => StoreErrorKind::Contention,
        "unsupported-format" => StoreErrorKind::UnsupportedFormat,
        "failed" | "storage-error" | "indeterminate" => StoreErrorKind::Storage,
        _ => StoreErrorKind::Corrupt,
    };
    problem(kind, format!("browser store outcome: {}", status(response)))
}

pub(super) fn string(value: &Value) -> Result<String, StoreError> {
    value
        .as_str()
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| corrupt("missing text field"))
}

pub(super) fn bytes(value: &Value) -> Result<Vec<u8>, StoreError> {
    value
        .as_array()
        .ok_or_else(|| corrupt("missing byte array"))?
        .iter()
        .map(|value| {
            value
                .as_u64()
                .and_then(|byte| u8::try_from(byte).ok())
                .ok_or_else(|| corrupt("invalid byte"))
        })
        .collect()
}

pub(super) fn checkpoint(value: &Value) -> Result<Checkpoint, StoreError> {
    let format_version = string(&value["formatVersion"])?;
    if !matches!(
        format_version.as_str(),
        FORMAT
            | PROMISE_FORMAT
            | ASYNC_FORMAT
            | EXCEPTION_FORMAT
            | BINDINGS_FORMAT
            | ITERATORS_FORMAT
            | MAP_ITERATION_FORMAT
            | BOUND_FUNCTIONS_FORMAT
            | SPREAD_FORMAT
            | OBJECT_REST_SPREAD_FORMAT
            | OBJECT_METHODS_FORMAT
            | EXACT_MATH_FORMAT
            | ARRAY_METHODS_FORMAT
            | COALESCING_FORMAT
            | EXPONENTIATION_FORMAT
            | BITWISE_FORMAT
            | BOXED_SCALARS_FORMAT
            | DURABLE_SET_FORMAT
            | SET_COMPOSITION_FORMAT
            | NATIVE_ERRORS_FORMAT
            | AGGREGATE_ERROR_FORMAT
            | GENERATORS_FORMAT
            | PROMISE_COMBINATORS_FORMAT
            | TEMPLATE_LITERALS_FORMAT
            | UINT8ARRAY_ITERATION_FORMAT
            | BASE_CLASSES_FORMAT
            | NEW_TARGET_FORMAT
            | DERIVED_CLASSES_FORMAT
            | REFLECT_CALL_FORMAT
            | ARGUMENTS_OBJECT_FORMAT
            | PUBLIC_CLASS_ELEMENTS_FORMAT
            | PRIVATE_CLASS_ELEMENTS_FORMAT
            | OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT_FORMAT
            | ASYNC_ITERATION_FORMAT
            | ASYNC_GENERATORS_FORMAT
            | ASSIGNMENT_PATTERNS_FORMAT
            | REGEXP_FORMAT
            | super::REGEXP_LOOKAHEAD_FORMAT
            | super::STRING_CODE_UNITS_FORMAT
            | super::BIGINT_PRIMITIVE_FORMAT
            | super::BIGINT_ARITHMETIC_FORMAT
            | super::STRING_CHAR_CODE_AT_FORMAT
            | super::ARRAY_CALLBACK_METHODS_FORMAT
            | LARGE_BYTE_VIEWS_FORMAT
            | super::TYPED_ARRAY_SET_FORMAT
            | super::NAMED_ASYNC_FUNCTIONS_FORMAT
            | super::ARRAY_REDUCTION_FORMAT
            | super::REGEXP_PROPERTIES_FORMAT
            | super::STRING_FROM_CODE_POINT_FORMAT
            | super::ARRAY_PROTOTYPE_TO_STRING_FORMAT
            | super::BIGINT_OBJECTS_FORMAT
            | super::BIGINT_COMPARISONS_FORMAT
            | super::BIGINT_OPERATORS_FORMAT
            | super::OBJECT_DESCRIPTORS_FORMAT
            | super::JSON_FORMAT
            | super::PROXY_FORMAT
            | GUEST_SYMBOLS_FORMAT
            | REFLECTION_KEYS_FORMAT
            | FOR_IN_FORMAT
            | PROMISE_METHODS_FORMAT
            | STRING_ITERATORS_FORMAT
            | BINDING_PATTERNS_FORMAT
    ) && consumer_format(&format_version).is_none()
    {
        return Err(problem(StoreErrorKind::UnsupportedFormat, format_version));
    }
    Ok(Checkpoint {
        revision: string(&value["revision"])?,
        format_version,
    })
}

pub(super) fn parse_head(head: &Value) -> Result<Head, StoreError> {
    let Checkpoint {
        revision,
        format_version,
    } = checkpoint(head)?;
    let frontier = string(&head["frontier"])?;
    if !is_canonical_frontier(&frontier) {
        return Err(corrupt("invalid checkpoint frontier"));
    }
    Ok(Head {
        revision,
        format_version,
        frontier,
        consumer: bytes(&head["consumer"])?,
    })
}

pub(super) fn key(point: &PointKey) -> Value {
    json!([point.space as u8, point.key])
}

#[derive(Default)]
pub struct BrowserStore {
    sequence: Cell<u64>,
    writer: Cell<bool>,
    pending: RefCell<Option<(Option<String>, String)>>,
}

impl BrowserStore {
    fn request(&self, mut request: Value) -> Result<Value, StoreError> {
        let id = self.sequence.get();
        self.sequence.set(
            id.checked_add(1)
                .ok_or_else(|| transport("exhausted store request identifiers"))?,
        );
        let id = id.to_string();
        request["id"] = json!(id);
        write_frame(&request)?;
        let response = read_frame()?;
        if response["id"].as_str() != Some(id.as_str()) {
            return Err(corrupt("store response does not match the live request"));
        }
        Ok(response)
    }

    fn read_point_length(
        &self,
        revision: Option<&str>,
        point: &PointKey,
        max_bytes: usize,
        ordinary: bool,
    ) -> Result<Option<usize>, StoreError> {
        let response = self.request(json!({
            "op": "read", "revision": revision, "keys": [key(point)],
            "maxBytes": max_bytes.min(u32::MAX as usize),
            "pointSize": ordinary, "lengthOnly": !ordinary,
        }))?;
        if status(&response) != "length" {
            return Err(outcome_error(&response));
        }
        match response.get("length") {
            Some(Value::Null) => Ok(None),
            Some(value) => value
                .as_u64()
                .and_then(|len| usize::try_from(len).ok())
                .filter(|&len| len <= max_bytes)
                .map(Some)
                .ok_or_else(|| corrupt("invalid point length")),
            None => Err(corrupt("missing point length")),
        }
    }

    fn read_points(
        &self,
        revision: Option<&str>,
        keys: &[PointKey],
        max_bytes: Option<usize>,
    ) -> Result<Vec<Option<Vec<u8>>>, StoreError> {
        let mut request = json!({
            "op": "read", "revision": revision,
            "keys": keys.iter().map(key).collect::<Vec<_>>(),
        });
        if let Some(max_bytes) = max_bytes {
            request["maxBytes"] = json!(max_bytes);
        }
        let response = self.request(request)?;
        if status(&response) != "read" {
            return Err(outcome_error(&response));
        }
        let records = response["records"]
            .as_array()
            .filter(|records| records.len() == keys.len())
            .ok_or_else(|| corrupt("point response length does not match request"))?;
        records
            .iter()
            .map(|record| {
                if record.is_null() {
                    Ok(None)
                } else {
                    if let Some(max_bytes) = max_bytes {
                        if record
                            .as_array()
                            .is_some_and(|array| array.len() > max_bytes)
                        {
                            return Err(corrupt("point exceeds its byte limit"));
                        }
                    }
                    bytes(record).map(Some)
                }
            })
            .collect()
    }
}

struct BrowserPrecopyPoint<'a> {
    store: &'a BrowserStore,
    revision: Option<&'a str>,
    point: &'a PointKey,
    len: usize,
}

impl PrecopyPoint for BrowserPrecopyPoint<'_> {
    fn len(&self) -> usize {
        self.len
    }

    fn byte(&mut self, offset: usize) -> Result<Option<u8>, StoreError> {
        if offset >= self.len {
            return Ok(None);
        }
        let response = self.store.request(json!({
            "op": "read", "revision": self.revision, "keys": [key(self.point)],
            "maxBytes": self.len, "byteOffset": offset,
        }))?;
        if status(&response) != "read" {
            return Err(outcome_error(&response));
        }
        let records = response["records"]
            .as_array()
            .filter(|records| records.len() == 1)
            .ok_or_else(|| corrupt("invalid point probe response"))?;
        let selected = records[0]
            .as_array()
            .filter(|selected| selected.len() == 1)
            .and_then(|selected| selected[0].as_u64())
            .and_then(|byte| u8::try_from(byte).ok())
            .ok_or_else(|| corrupt("invalid point probe byte"))?;
        Ok(Some(selected))
    }
}

impl Store for BrowserStore {
    type Group<'a> = BrowserGroup<'a>;

    fn snapshot(&self) -> Result<Option<Head>, StoreError> {
        let response = self.request(json!({"op": "open"}))?;
        match status(&response) {
            "fresh" => Ok(None),
            "open" => {
                let head = parse_head(&response["head"])?;
                // Logical transfer also uses parse_head. This adapter qualifies
                // its checkpoint formats separately from native SQLite.
                if matches!(
                    head.format_version.as_str(),
                    super::REGEXP_LOOKAHEAD_FORMAT
                        | super::REGEXP_LOOKAHEAD_CONSUMER_MESSAGE_DELIVERY_FORMAT
                        | super::STRING_CODE_UNITS_FORMAT
                        | super::STRING_CODE_UNITS_CONSUMER_MESSAGE_DELIVERY_FORMAT
                        | super::BIGINT_PRIMITIVE_FORMAT
                        | super::BIGINT_PRIMITIVE_CONSUMER_MESSAGE_DELIVERY_FORMAT
                        | super::BIGINT_ARITHMETIC_FORMAT
                        | super::BIGINT_ARITHMETIC_CONSUMER_MESSAGE_DELIVERY_FORMAT
                        | super::STRING_CHAR_CODE_AT_FORMAT
                        | super::STRING_CHAR_CODE_AT_CONSUMER_MESSAGE_DELIVERY_FORMAT
                        | super::ARRAY_CALLBACK_METHODS_FORMAT
                        | super::ARRAY_CALLBACK_METHODS_CONSUMER_MESSAGE_DELIVERY_FORMAT
                ) {
                    return Err(incompatible_format());
                }
                Ok(Some(head))
            }
            _ => Err(outcome_error(&response)),
        }
    }

    fn read(&self, snapshot: &Head, keys: &[PointKey]) -> Result<Vec<Option<Vec<u8>>>, StoreError> {
        self.read_points(Some(&snapshot.revision), keys, None)
    }

    fn batch(
        &self,
        snapshot: &Head,
        revision: &str,
    ) -> Result<Option<Vec<OutboundRecord>>, StoreError> {
        if self.pending.borrow().is_some() {
            return Err(problem(
                StoreErrorKind::Contention,
                "publication must be reconciled before reading output",
            ));
        }
        let response = self.request(json!({
            "op": "batch", "revision": snapshot.revision, "batchRevision": revision,
        }))?;
        match status(&response) {
            "absent" => Ok(None),
            "batch" => response["records"]
                .as_array()
                .ok_or_else(|| corrupt("missing retained batch records"))?
                .iter()
                .enumerate()
                .map(|(index, record)| {
                    let ordinal = index as u64;
                    if record["id"][0].as_str() != Some(revision)
                        || record["id"][1].as_u64() != Some(ordinal)
                    {
                        return Err(corrupt("invalid retained batch identifier"));
                    }
                    Ok(OutboundRecord {
                        revision: revision.into(),
                        ordinal,
                        tag: record["tag"]
                            .as_u64()
                            .and_then(|tag| u32::try_from(tag).ok())
                            .ok_or_else(|| corrupt("invalid output tag"))?,
                        payload: bytes(&record["payload"])?,
                    })
                })
                .collect::<Result<Vec<_>, _>>()
                .map(Some),
            _ => Err(outcome_error(&response)),
        }
    }

    fn begin(&self, expected: Option<&str>) -> Result<Self::Group<'_>, StoreError> {
        if self.writer.get() || self.pending.borrow().is_some() {
            return Err(problem(
                StoreErrorKind::Contention,
                "checkpoint writer is active",
            ));
        }
        let head = self.snapshot()?;
        if head.as_ref().map(|head| head.revision.as_str()) != expected {
            return Err(problem(
                StoreErrorKind::Conflict,
                "begin expected a different checkpoint",
            ));
        }
        self.writer.set(true);
        Ok(BrowserGroup {
            store: self,
            format: selected_format(head.as_ref()),
            expected: head,
            consumer_lineage: None,
            sealed: Delta::new(),
            delivery: None,
            outputs: Vec::new(),
            completed: 0,
            live: true,
        })
    }

    fn reconcile(&self, expected: Option<&str>, attempt: &str, settled: bool) -> Reconciliation {
        if !settled {
            return Reconciliation::Unresolved;
        }
        if let Some((pending_expected, pending_revision)) = self.pending.borrow().as_ref() {
            if pending_expected.as_deref() != expected || pending_revision != attempt {
                return Reconciliation::Unresolved;
            }
        }
        let Ok(response) = self.request(json!({
            "op": "reconcile", "expected": expected, "attempt": attempt, "settled": settled,
        })) else {
            return Reconciliation::Unresolved;
        };
        let result = match status(&response) {
            "committed" => match checkpoint(&response["checkpoint"]) {
                Ok(value) if value.revision == attempt => Reconciliation::Committed(value),
                _ => Reconciliation::Unresolved,
            },
            "unpublished" => Reconciliation::Unpublished,
            _ => Reconciliation::Unresolved,
        };
        if result != Reconciliation::Unresolved {
            self.pending.replace(None);
        }
        result
    }
}

type Delta = BTreeMap<PointKey, Option<Vec<u8>>>;

pub struct BrowserGroup<'a> {
    store: &'a BrowserStore,
    expected: Option<Head>,
    format: &'static str,
    consumer_lineage: Option<[u8; 32]>,
    sealed: Delta,
    delivery: Option<(Delta, usize)>,
    outputs: Vec<Output>,
    completed: u64,
    live: bool,
}

fn stage_records(delta: &mut Delta, changes: &[Change]) {
    for change in changes {
        match change {
            Change::Put(point, value) => delta.insert(point.clone(), Some(value.clone())),
            Change::Delete(point) => delta.insert(point.clone(), None),
        };
    }
}

impl BrowserGroup<'_> {
    fn check_open(&self) -> Result<(), StoreError> {
        if !self.live {
            return Err(transport("checkpoint group is closed"));
        }
        Ok(())
    }

    fn abort(&mut self) {
        if self.live {
            self.live = false;
            self.consumer_lineage = None;
            self.sealed.clear();
            self.delivery = None;
            self.outputs.clear();
            self.store.writer.set(false);
        }
    }

    fn select_format(&mut self, format: &'static str) -> Result<(), StoreError> {
        self.check_open()?;
        assert!(self.delivery.is_none(), "delivery is active");
        if self.format == format {
            return Ok(());
        }
        if self.format != FORMAT
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.format = format;
        Ok(())
    }
}

impl Drop for BrowserGroup<'_> {
    fn drop(&mut self) {
        self.abort();
    }
}

impl StoreGroup for BrowserGroup<'_> {
    fn checkpoint_format(&self) -> &str {
        self.format
    }

    fn enable_promise_format(&mut self) -> Result<(), StoreError> {
        self.select_format(PROMISE_FORMAT)
    }

    fn enable_async_format(&mut self) -> Result<(), StoreError> {
        self.select_format(ASYNC_FORMAT)
    }

    fn enable_exception_format(&mut self) -> Result<(), StoreError> {
        self.select_format(EXCEPTION_FORMAT)
    }

    fn enable_bindings_format(&mut self) -> Result<(), StoreError> {
        self.select_format(BINDINGS_FORMAT)
    }

    fn enable_iterators_format(&mut self) -> Result<(), StoreError> {
        self.select_format(ITERATORS_FORMAT)
    }

    fn enable_map_iteration_format(&mut self) -> Result<(), StoreError> {
        self.select_format(MAP_ITERATION_FORMAT)
    }

    fn enable_binding_patterns_format(&mut self) -> Result<(), StoreError> {
        self.select_format(BINDING_PATTERNS_FORMAT)
    }

    fn enable_string_iterators_format(&mut self) -> Result<(), StoreError> {
        self.select_format(STRING_ITERATORS_FORMAT)
    }

    fn enable_bound_functions_format(&mut self) -> Result<(), StoreError> {
        self.select_format(BOUND_FUNCTIONS_FORMAT)
    }

    fn enable_spread_format(&mut self) -> Result<(), StoreError> {
        self.select_format(SPREAD_FORMAT)
    }

    fn enable_coalescing_format(&mut self) -> Result<(), StoreError> {
        self.select_format(COALESCING_FORMAT)
    }
    fn supports_consumer_message_delivery(&self) -> bool {
        true
    }

    fn fail_group(&mut self) {
        self.abort();
    }

    fn consumer_lineage(&self) -> Option<[u8; 32]> {
        self.consumer_lineage
    }

    fn bind_consumer_lineage(&mut self, enrollment: ConsumerEnrollment) -> Result<(), StoreError> {
        if !self.live
            || self.delivery.is_some()
            || consumer_format(self.format).is_none()
            || self.consumer_lineage.is_some()
        {
            return Err(incompatible_format());
        }
        self.consumer_lineage = Some(enrollment.into_lineage());
        Ok(())
    }

    fn enable_consumer_message_delivery_format(&mut self) -> Result<(), StoreError> {
        if self.delivery.is_some()
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }

    fn enable_bitwise_consumer_message_delivery_format(&mut self) -> Result<(), StoreError> {
        if self.delivery.is_some()
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(BITWISE_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_boxed_scalars_consumer_message_delivery_format(&mut self) -> Result<(), StoreError> {
        if self.delivery.is_some()
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(BOXED_SCALARS_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_durable_set_consumer_message_delivery_format(&mut self) -> Result<(), StoreError> {
        if self.delivery.is_some()
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(DURABLE_SET_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_set_composition_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some()
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(SET_COMPOSITION_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_native_errors_consumer_message_delivery_format(&mut self) -> Result<(), StoreError> {
        if self.delivery.is_some()
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(NATIVE_ERRORS_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_aggregate_error_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some()
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(AGGREGATE_ERROR_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_generators_consumer_message_delivery_format(&mut self) -> Result<(), StoreError> {
        if self.delivery.is_some()
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(GENERATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_promise_combinators_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some()
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(PROMISE_COMBINATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_template_literals_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some()
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(TEMPLATE_LITERALS_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_uint8array_iteration_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some()
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(UINT8ARRAY_ITERATION_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_base_classes_consumer_message_delivery_format(&mut self) -> Result<(), StoreError> {
        if self.delivery.is_some()
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(BASE_CLASSES_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_new_target_consumer_message_delivery_format(&mut self) -> Result<(), StoreError> {
        if self.delivery.is_some()
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(NEW_TARGET_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_derived_classes_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some()
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(DERIVED_CLASSES_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_reflect_call_consumer_message_delivery_format(&mut self) -> Result<(), StoreError> {
        if self.delivery.is_some()
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(REFLECT_CALL_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_arguments_object_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some()
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(ARGUMENTS_OBJECT_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_public_class_elements_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some()
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(PUBLIC_CLASS_ELEMENTS_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_private_class_elements_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some()
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(PRIVATE_CLASS_ELEMENTS_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_optional_chains_and_logical_assignment_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some()
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_async_iteration_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some()
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(ASYNC_ITERATION_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_async_generators_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some()
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(ASYNC_GENERATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_assignment_patterns_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some()
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(ASSIGNMENT_PATTERNS_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }

    fn enable_regexp_consumer_message_delivery_format(&mut self) -> Result<(), StoreError> {
        if self.delivery.is_some()
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(REGEXP_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }

    fn enable_large_byte_views_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some()
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(LARGE_BYTE_VIEWS_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }

    fn enable_named_async_functions_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some()
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(super::NAMED_ASYNC_FUNCTIONS_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_array_reduction_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some()
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(super::ARRAY_REDUCTION_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_regexp_properties_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some()
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(super::REGEXP_PROPERTIES_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_string_from_code_point_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some()
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(super::STRING_FROM_CODE_POINT_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_array_prototype_to_string_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some()
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(super::ARRAY_PROTOTYPE_TO_STRING_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_bigint_objects_consumer_message_delivery_format(&mut self) -> Result<(), StoreError> {
        if self.delivery.is_some()
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(super::BIGINT_OBJECTS_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_bigint_comparisons_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some()
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(super::BIGINT_COMPARISONS_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_bigint_operators_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some()
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(super::BIGINT_OPERATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_object_descriptors_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some()
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(super::OBJECT_DESCRIPTORS_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_json_consumer_message_delivery_format(&mut self) -> Result<(), StoreError> {
        if self.delivery.is_some()
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(super::JSON_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_proxy_consumer_message_delivery_format(&mut self) -> Result<(), StoreError> {
        if self.delivery.is_some()
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(super::PROXY_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }

    fn enable_exponentiation_format(&mut self) -> Result<(), StoreError> {
        self.select_format(EXPONENTIATION_FORMAT)
    }

    fn enable_bitwise_format(&mut self) -> Result<(), StoreError> {
        self.select_format(BITWISE_FORMAT)
    }
    fn enable_boxed_scalars_format(&mut self) -> Result<(), StoreError> {
        self.select_format(BOXED_SCALARS_FORMAT)
    }
    fn enable_durable_set_format(&mut self) -> Result<(), StoreError> {
        self.select_format(DURABLE_SET_FORMAT)
    }
    fn enable_set_composition_format(&mut self) -> Result<(), StoreError> {
        self.select_format(SET_COMPOSITION_FORMAT)
    }
    fn enable_native_errors_format(&mut self) -> Result<(), StoreError> {
        self.select_format(NATIVE_ERRORS_FORMAT)
    }
    fn enable_aggregate_error_format(&mut self) -> Result<(), StoreError> {
        self.select_format(AGGREGATE_ERROR_FORMAT)
    }
    fn enable_generators_format(&mut self) -> Result<(), StoreError> {
        self.select_format(GENERATORS_FORMAT)
    }
    fn enable_promise_combinators_format(&mut self) -> Result<(), StoreError> {
        self.select_format(PROMISE_COMBINATORS_FORMAT)
    }
    fn enable_template_literals_format(&mut self) -> Result<(), StoreError> {
        self.select_format(TEMPLATE_LITERALS_FORMAT)
    }
    fn enable_uint8array_iteration_format(&mut self) -> Result<(), StoreError> {
        self.select_format(UINT8ARRAY_ITERATION_FORMAT)
    }
    fn enable_base_classes_format(&mut self) -> Result<(), StoreError> {
        self.select_format(BASE_CLASSES_FORMAT)
    }
    fn enable_new_target_format(&mut self) -> Result<(), StoreError> {
        self.select_format(NEW_TARGET_FORMAT)
    }
    fn enable_derived_classes_format(&mut self) -> Result<(), StoreError> {
        self.select_format(DERIVED_CLASSES_FORMAT)
    }
    fn enable_reflect_call_format(&mut self) -> Result<(), StoreError> {
        self.select_format(REFLECT_CALL_FORMAT)
    }
    fn enable_arguments_object_format(&mut self) -> Result<(), StoreError> {
        self.select_format(ARGUMENTS_OBJECT_FORMAT)
    }
    fn enable_public_class_elements_format(&mut self) -> Result<(), StoreError> {
        self.select_format(PUBLIC_CLASS_ELEMENTS_FORMAT)
    }
    fn enable_private_class_elements_format(&mut self) -> Result<(), StoreError> {
        self.select_format(PRIVATE_CLASS_ELEMENTS_FORMAT)
    }
    fn enable_optional_chains_and_logical_assignment_format(&mut self) -> Result<(), StoreError> {
        self.select_format(OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT_FORMAT)
    }
    fn enable_async_iteration_format(&mut self) -> Result<(), StoreError> {
        self.select_format(ASYNC_ITERATION_FORMAT)
    }
    fn enable_async_generators_format(&mut self) -> Result<(), StoreError> {
        self.select_format(ASYNC_GENERATORS_FORMAT)
    }
    fn enable_assignment_patterns_format(&mut self) -> Result<(), StoreError> {
        self.select_format(ASSIGNMENT_PATTERNS_FORMAT)
    }

    fn enable_regexp_format(&mut self) -> Result<(), StoreError> {
        self.select_format(REGEXP_FORMAT)
    }

    fn enable_large_byte_views_format(&mut self) -> Result<(), StoreError> {
        self.select_format(LARGE_BYTE_VIEWS_FORMAT)
    }

    fn enable_named_async_functions_format(&mut self) -> Result<(), StoreError> {
        self.select_format(super::NAMED_ASYNC_FUNCTIONS_FORMAT)
    }
    fn enable_array_reduction_format(&mut self) -> Result<(), StoreError> {
        self.select_format(super::ARRAY_REDUCTION_FORMAT)
    }
    fn enable_regexp_properties_format(&mut self) -> Result<(), StoreError> {
        self.select_format(super::REGEXP_PROPERTIES_FORMAT)
    }
    fn enable_string_from_code_point_format(&mut self) -> Result<(), StoreError> {
        self.select_format(super::STRING_FROM_CODE_POINT_FORMAT)
    }
    fn enable_array_prototype_to_string_format(&mut self) -> Result<(), StoreError> {
        self.select_format(super::ARRAY_PROTOTYPE_TO_STRING_FORMAT)
    }
    fn enable_bigint_objects_format(&mut self) -> Result<(), StoreError> {
        self.select_format(super::BIGINT_OBJECTS_FORMAT)
    }
    fn enable_bigint_comparisons_format(&mut self) -> Result<(), StoreError> {
        self.select_format(super::BIGINT_COMPARISONS_FORMAT)
    }
    fn enable_bigint_operators_format(&mut self) -> Result<(), StoreError> {
        self.select_format(super::BIGINT_OPERATORS_FORMAT)
    }
    fn enable_object_descriptors_format(&mut self) -> Result<(), StoreError> {
        self.select_format(super::OBJECT_DESCRIPTORS_FORMAT)
    }
    fn enable_json_format(&mut self) -> Result<(), StoreError> {
        self.select_format(super::JSON_FORMAT)
    }
    fn enable_proxy_format(&mut self) -> Result<(), StoreError> {
        self.select_format(super::PROXY_FORMAT)
    }

    fn enable_guest_symbols_format(&mut self) -> Result<(), StoreError> {
        self.select_format(GUEST_SYMBOLS_FORMAT)
    }

    fn enable_array_methods_format(&mut self) -> Result<(), StoreError> {
        self.select_format(ARRAY_METHODS_FORMAT)
    }

    fn enable_exact_math_format(&mut self) -> Result<(), StoreError> {
        self.select_format(EXACT_MATH_FORMAT)
    }

    fn enable_object_methods_format(&mut self) -> Result<(), StoreError> {
        self.select_format(OBJECT_METHODS_FORMAT)
    }

    fn enable_object_rest_spread_format(&mut self) -> Result<(), StoreError> {
        self.select_format(OBJECT_REST_SPREAD_FORMAT)
    }

    fn enable_reflection_keys_format(&mut self) -> Result<(), StoreError> {
        self.select_format(REFLECTION_KEYS_FORMAT)
    }

    fn enable_for_in_format(&mut self) -> Result<(), StoreError> {
        self.select_format(FOR_IN_FORMAT)
    }

    fn enable_promise_methods_format(&mut self) -> Result<(), StoreError> {
        self.select_format(PROMISE_METHODS_FORMAT)
    }

    fn stage_group(&mut self, changes: &[Change]) -> Result<(), StoreError> {
        self.check_open()?;
        assert!(self.delivery.is_none(), "delivery is active");
        stage_records(&mut self.sealed, changes);
        Ok(())
    }

    fn begin_delivery(&mut self) -> Result<(), StoreError> {
        self.check_open()?;
        assert!(self.delivery.is_none(), "delivery is active");
        self.delivery = Some((Delta::new(), self.outputs.len()));
        Ok(())
    }

    fn stage(&mut self, changes: &[Change], outputs: &[Output]) -> Result<(), StoreError> {
        self.check_open()?;
        let (records, _) = self.delivery.as_mut().expect("no active delivery");
        stage_records(records, changes);
        self.outputs.extend_from_slice(outputs);
        Ok(())
    }

    fn read(&mut self, keys: &[PointKey]) -> Result<Vec<Option<Vec<u8>>>, StoreError> {
        self.check_open()?;
        let mut missing = Vec::new();
        let mut entries = Vec::with_capacity(keys.len());
        for (index, key) in keys.iter().enumerate() {
            match self
                .delivery
                .as_ref()
                .and_then(|(records, _)| records.get(key))
                .or_else(|| self.sealed.get(key))
            {
                Some(value) => entries.push(value.clone()),
                None => {
                    missing.push((index, key.clone()));
                    entries.push(None);
                }
            }
        }
        if !missing.is_empty() {
            let (indices, points): (Vec<_>, Vec<_>) = missing.into_iter().unzip();
            let revision = self.expected.as_ref().map(|head| head.revision.as_str());
            match self.store.read_points(revision, &points, None) {
                Ok(values) => {
                    for (index, value) in indices.into_iter().zip(values) {
                        entries[index] = value;
                    }
                }
                Err(error) => {
                    self.abort();
                    return Err(error);
                }
            }
        }
        Ok(entries)
    }

    fn read_bounded(
        &mut self,
        key: &PointKey,
        max_bytes: usize,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        self.check_open()?;
        let cached = self
            .delivery
            .as_ref()
            .and_then(|(delta, _)| delta.get(key))
            .or_else(|| self.sealed.get(key));
        let result = match cached {
            Some(Some(value)) if value.len() > max_bytes => {
                Err(corrupt("point exceeds its byte limit"))
            }
            Some(value) => Ok(value.clone()),
            None => {
                let revision = self.expected.as_ref().map(|head| head.revision.as_str());
                self.store
                    .read_points(revision, std::slice::from_ref(key), Some(max_bytes))
                    .map(|mut entries| entries.pop().expect("one bounded read entry"))
            }
        };
        if result.is_err() {
            self.abort();
        }
        result
    }

    fn read_bounded_with_probe(
        &mut self,
        point: &PointKey,
        max_bytes: usize,
        approve: &mut dyn FnMut(&mut dyn PrecopyPoint) -> Result<bool, StoreError>,
    ) -> Result<PrecopyRead, StoreError> {
        self.check_open()?;
        let result = (|| {
            let cached = self
                .delivery
                .as_ref()
                .and_then(|(delta, _)| delta.get(point))
                .or_else(|| self.sealed.get(point));
            match cached {
                Some(None) => return Ok(PrecopyRead::Missing),
                Some(Some(value)) => {
                    if value.len() > max_bytes {
                        return Err(corrupt("point exceeds its byte limit"));
                    }
                    return if approve(&mut super::BorrowedPrecopyPoint(value))? {
                        Ok(PrecopyRead::Present(value.clone()))
                    } else {
                        Ok(PrecopyRead::Refused)
                    };
                }
                None => {}
            }
            let revision = self.expected.as_ref().map(|head| head.revision.as_str());
            let Some(len) = self
                .store
                .read_point_length(revision, point, max_bytes, true)?
            else {
                return Ok(PrecopyRead::Missing);
            };
            let mut probe = BrowserPrecopyPoint {
                store: self.store,
                revision,
                point,
                len,
            };
            if !approve(&mut probe)? {
                return Ok(PrecopyRead::Refused);
            }
            let mut records =
                self.store
                    .read_points(revision, std::slice::from_ref(point), Some(len))?;
            match records.pop().flatten() {
                Some(bytes) if bytes.len() == len => Ok(PrecopyRead::Present(bytes)),
                _ => Err(corrupt("point length changed within the selected revision")),
            }
        })();
        if result.is_err() {
            self.abort();
        }
        result
    }

    fn read_artifact_len(
        &mut self,
        point: &PointKey,
        max_bytes: usize,
    ) -> Result<Option<usize>, StoreError> {
        self.check_open()?;
        let result = validate_artifact_key(point).and_then(|()| {
            let cached = self
                .delivery
                .as_ref()
                .and_then(|(delta, _)| delta.get(point))
                .or_else(|| self.sealed.get(point));
            let len = match cached {
                Some(value) => value.as_ref().map(Vec::len),
                None => {
                    let revision = self.expected.as_ref().map(|head| head.revision.as_str());
                    self.store
                        .read_point_length(revision, point, max_bytes, false)?
                }
            };
            bounded_artifact_len(len, max_bytes)
        });
        if result.is_err() {
            self.abort();
        }
        result
    }

    fn finish_delivery(&mut self) -> Result<(), StoreError> {
        self.check_open()?;
        let (records, _) = self.delivery.take().expect("no active delivery");
        let Some(completed) = self.completed.checked_add(1) else {
            self.abort();
            return Err(transport("group has too many deliveries"));
        };
        self.completed = completed;
        self.sealed.extend(records);
        Ok(())
    }

    fn discard_delivery(&mut self) -> Result<(), StoreError> {
        self.check_open()?;
        let (_, first_output) = self.delivery.take().expect("no active delivery");
        self.outputs.truncate(first_output);
        Ok(())
    }

    fn discard(self) -> Result<(), StoreError> {
        Ok(())
    }

    fn commit(self, next: NextHead, retire: &[String]) -> Publication {
        if let Err(error) = self.check_open() {
            return Publication::Failed(error);
        }
        assert!(self.delivery.is_none(), "delivery is active");
        if next.format_version != self.format
            || next.revision.is_empty()
            || retire.contains(&next.revision)
        {
            return Publication::Failed(transport("invalid publication metadata"));
        }
        let expected = self.expected.as_ref().map(|head| head.revision.as_str());
        let initial = self
            .expected
            .as_ref()
            .map_or("0", |head| head.frontier.as_str());
        let changes: Vec<_> = self
            .sealed
            .iter()
            .map(|(point, value)| match value {
                Some(value) => json!(["put", key(point), value]),
                None => json!(["delete", key(point)]),
            })
            .collect();
        let outputs: Vec<_> = self
            .outputs
            .iter()
            .map(|output| json!({"tag": output.tag, "payload": output.payload}))
            .collect();
        let response = self.store.request(json!({
            "op": "publish", "expected": expected, "changes": changes,
            "outputs": outputs, "retire": retire,
            "next": {
                "revision": next.revision, "formatVersion": next.format_version,
                "frontier": add_frontier(initial, self.completed), "consumer": next.consumer,
            },
        }));
        let result = match response {
            Ok(response) => match status(&response) {
                "committed" => match checkpoint(&response["checkpoint"]) {
                    Ok(value)
                        if value.revision == next.revision
                            && value.format_version == next.format_version =>
                    {
                        Publication::Committed(value)
                    }
                    _ => Publication::Indeterminate(corrupt(
                        "publication checkpoint did not match request",
                    )),
                },
                "conflict" => Publication::Conflict,
                "contention" => Publication::Contention(outcome_error(&response)),
                "failed" => Publication::Failed(outcome_error(&response)),
                _ => Publication::Indeterminate(outcome_error(&response)),
            },
            Err(error) => Publication::Indeterminate(error),
        };
        if matches!(result, Publication::Indeterminate(_)) {
            self.store
                .pending
                .replace(Some((expected.map(str::to_owned), next.revision)));
        }
        result
    }
}
