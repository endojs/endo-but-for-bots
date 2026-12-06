//! In-memory checkpoint adapter for native and WebAssembly embeddings.
//!
//! Cloning a handle shares the committed lineage without copying records.
//! Keeping a handle and dropping open groups models reopening after a crash;
//! this adapter derives durability from the lifetime of its in-memory image.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound::{Excluded, Included};
use std::rc::Rc;

use crate::heap::finalization_cells::{decode_cell_key, HELD, TOKEN_INDEX, TOKEN_INDEX_MARKER};

use super::{
    add_frontier, bounded_artifact_len, consumer_format, incompatible_format, problem,
    selected_format, validate_artifact_key, Change, Checkpoint, ConsumerEnrollment, Head, NextHead,
    OutboundRecord, Output, PointKey, Publication, Reconciliation, Store, StoreError,
    StoreErrorKind, StoreGroup, AGGREGATE_ERROR_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    AGGREGATE_ERROR_FORMAT, ARGUMENTS_OBJECT_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    ARGUMENTS_OBJECT_FORMAT, ARRAY_CALLBACK_METHODS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    ARRAY_CALLBACK_METHODS_FORMAT, ARRAY_METHODS_FORMAT,
    ARRAY_PROTOTYPE_TO_STRING_CONSUMER_MESSAGE_DELIVERY_FORMAT, ARRAY_PROTOTYPE_TO_STRING_FORMAT,
    ARRAY_REDUCTION_CONSUMER_MESSAGE_DELIVERY_FORMAT, ARRAY_REDUCTION_FORMAT,
    ASSIGNMENT_PATTERNS_CONSUMER_MESSAGE_DELIVERY_FORMAT, ASSIGNMENT_PATTERNS_FORMAT, ASYNC_FORMAT,
    ASYNC_GENERATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT, ASYNC_GENERATORS_FORMAT,
    ASYNC_ITERATION_CONSUMER_MESSAGE_DELIVERY_FORMAT, ASYNC_ITERATION_FORMAT,
    BASE_CLASSES_CONSUMER_MESSAGE_DELIVERY_FORMAT, BASE_CLASSES_FORMAT,
    BIGINT_ARITHMETIC_CONSUMER_MESSAGE_DELIVERY_FORMAT, BIGINT_ARITHMETIC_FORMAT,
    BIGINT_COMPARISONS_CONSUMER_MESSAGE_DELIVERY_FORMAT, BIGINT_COMPARISONS_FORMAT,
    BIGINT_OBJECTS_CONSUMER_MESSAGE_DELIVERY_FORMAT, BIGINT_OBJECTS_FORMAT,
    BIGINT_OPERATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT, BIGINT_OPERATORS_FORMAT,
    BIGINT_PRIMITIVE_CONSUMER_MESSAGE_DELIVERY_FORMAT, BIGINT_PRIMITIVE_FORMAT, BINDINGS_FORMAT,
    BINDING_PATTERNS_FORMAT, BITWISE_CONSUMER_MESSAGE_DELIVERY_FORMAT, BITWISE_FORMAT,
    BOUND_FUNCTIONS_FORMAT, BOXED_SCALARS_CONSUMER_MESSAGE_DELIVERY_FORMAT, BOXED_SCALARS_FORMAT,
    COALESCING_FORMAT, CONSUMER_MESSAGE_DELIVERY_FORMAT,
    DERIVED_CLASSES_CONSUMER_MESSAGE_DELIVERY_FORMAT, DERIVED_CLASSES_FORMAT,
    DURABLE_SET_CONSUMER_MESSAGE_DELIVERY_FORMAT, DURABLE_SET_FORMAT, EXACT_MATH_FORMAT,
    EXCEPTION_FORMAT, EXPONENTIATION_FORMAT, FORMAT, FOR_IN_FORMAT,
    GENERATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT, GENERATORS_FORMAT, GUEST_SYMBOLS_FORMAT,
    ITERATORS_FORMAT, JSON_CONSUMER_MESSAGE_DELIVERY_FORMAT, JSON_FORMAT,
    LARGE_BYTE_VIEWS_CONSUMER_MESSAGE_DELIVERY_FORMAT, LARGE_BYTE_VIEWS_FORMAT,
    MAP_ITERATION_FORMAT, NAMED_ASYNC_FUNCTIONS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    NAMED_ASYNC_FUNCTIONS_FORMAT, NATIVE_ERRORS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    NATIVE_ERRORS_FORMAT, NEW_TARGET_CONSUMER_MESSAGE_DELIVERY_FORMAT, NEW_TARGET_FORMAT,
    OBJECT_DESCRIPTORS_CONSUMER_MESSAGE_DELIVERY_FORMAT, OBJECT_DESCRIPTORS_FORMAT,
    OBJECT_METHODS_FORMAT, OBJECT_REST_SPREAD_FORMAT,
    OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    OPTIONAL_CHAINS_AND_LOGICAL_ASSIGNMENT_FORMAT,
    PRIVATE_CLASS_ELEMENTS_CONSUMER_MESSAGE_DELIVERY_FORMAT, PRIVATE_CLASS_ELEMENTS_FORMAT,
    PROMISE_COMBINATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT, PROMISE_COMBINATORS_FORMAT,
    PROMISE_FORMAT, PROMISE_METHODS_FORMAT, PROXY_CONSUMER_MESSAGE_DELIVERY_FORMAT, PROXY_FORMAT,
    PUBLIC_CLASS_ELEMENTS_CONSUMER_MESSAGE_DELIVERY_FORMAT, PUBLIC_CLASS_ELEMENTS_FORMAT,
    REFLECTION_KEYS_FORMAT, REFLECT_CALL_CONSUMER_MESSAGE_DELIVERY_FORMAT, REFLECT_CALL_FORMAT,
    REGEXP_CONSUMER_MESSAGE_DELIVERY_FORMAT, REGEXP_FORMAT,
    REGEXP_LOOKAHEAD_CONSUMER_MESSAGE_DELIVERY_FORMAT, REGEXP_LOOKAHEAD_FORMAT,
    REGEXP_PROPERTIES_CONSUMER_MESSAGE_DELIVERY_FORMAT, REGEXP_PROPERTIES_FORMAT,
    SET_COMPOSITION_CONSUMER_MESSAGE_DELIVERY_FORMAT, SET_COMPOSITION_FORMAT, SPREAD_FORMAT,
    STRING_CHAR_CODE_AT_CONSUMER_MESSAGE_DELIVERY_FORMAT, STRING_CHAR_CODE_AT_FORMAT,
    STRING_CODE_UNITS_CONSUMER_MESSAGE_DELIVERY_FORMAT, STRING_CODE_UNITS_FORMAT,
    STRING_FROM_CODE_POINT_CONSUMER_MESSAGE_DELIVERY_FORMAT, STRING_FROM_CODE_POINT_FORMAT,
    STRING_ITERATORS_FORMAT, TEMPLATE_LITERALS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    TEMPLATE_LITERALS_FORMAT, TYPED_ARRAY_SET_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    TYPED_ARRAY_SET_FORMAT, UINT8ARRAY_ITERATION_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    UINT8ARRAY_ITERATION_FORMAT,
};

#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
mod finalization_inventory;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
pub use finalization_inventory::MemoryFinalizationInventory;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
mod finalization_projection;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
mod gc_queries;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
pub use finalization_projection::MemoryFinalizationSource;
#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
pub use gc_queries::MemorySourcePin;
#[cfg(all(test, feature = "gc-queries", not(target_arch = "wasm32")))]
mod cleanup_publication_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod finalization_tests;

#[cfg(all(
    any(test, feature = "native-finalization"),
    feature = "gc-queries",
    not(target_arch = "wasm32")
))]
#[derive(Default)]
pub(crate) struct GroupEligibility {
    pub(crate) history: super::finalization_eligibility::history::History,
    pub(crate) undo: super::finalization_eligibility::history::Undo,
}

#[cfg(all(
    any(test, feature = "native-finalization"),
    feature = "gc-queries",
    not(target_arch = "wasm32")
))]
pub(crate) type EligibilityBinding = Rc<RefCell<GroupEligibility>>;

type Delta = BTreeMap<PointKey, Option<Vec<u8>>>;

fn registration_format(format: &str) -> bool {
    #[cfg(all(
        any(test, feature = "native-finalization"),
        feature = "gc-queries",
        not(target_arch = "wasm32")
    ))]
    if format == super::FINALIZATION_CLEANUP_FORMAT {
        return true;
    }
    format == super::FINALIZATION_CELLS_FORMAT
}

fn is_finalization_token(key: &PointKey) -> bool {
    key.space == super::Space::Heap && key.key.first() == Some(&TOKEN_INDEX)
}

/// The next operation at the selected fault boundary consumes this fault.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MemoryFault {
    StageWrite,
    Contention,
    BeforePublication,
    LostAcknowledgement,
    PendingPublication,
    SnapshotRead,
}

#[derive(Clone, Default)]
pub struct MemoryStore {
    image: Rc<RefCell<Image>>,
}

#[derive(Default)]
struct Image {
    head: Option<Head>,
    // Pins retain an allocation identity across retries, independently of
    // head metadata and without keeping a copy of the committed records.
    #[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
    publication: Rc<()>,
    records: BTreeMap<PointKey, Vec<u8>>,
    // Registration writers use this index for successors. Each edit updates
    // the writer index so successors never traverse masked keys.
    finalization_tokens: Option<BTreeSet<PointKey>>,
    batches: BTreeMap<String, Vec<OutboundRecord>>,
    revisions: BTreeSet<String>,
    #[cfg(feature = "checkpoint-transfer")]
    history: BTreeMap<String, super::transfer::HistoryEntry>,
    #[cfg(all(
        any(test, feature = "native-finalization"),
        feature = "gc-queries",
        not(target_arch = "wasm32")
    ))]
    // A bound group or pending publication temporarily owns this history.
    eligibility: Option<super::finalization_eligibility::history::History>,
    #[cfg(all(feature = "native-finalization", not(target_arch = "wasm32")))]
    // Admission is published with the checkpoint and its history.
    native_finalization: bool,
    writer: bool,
    fault: Option<MemoryFault>,
    #[cfg(all(test, feature = "gc-queries", not(target_arch = "wasm32")))]
    collection_fault: Option<PointKey>,
    pending: Option<Prepared>,
}

struct Prepared {
    head: Head,
    records: Delta,
    outputs: Vec<Output>,
    retire: Vec<String>,
    #[cfg(all(
        any(test, feature = "native-finalization"),
        feature = "gc-queries",
        not(target_arch = "wasm32")
    ))]
    eligibility: Option<GroupEligibility>,
    #[cfg(all(feature = "native-finalization", not(target_arch = "wasm32")))]
    native_finalization: bool,
}

pub struct MemoryGroup<'a> {
    store: &'a MemoryStore,
    expected: Option<Head>,
    format: &'static str,
    consumer_lineage: Option<[u8; 32]>,
    sealed: Delta,
    #[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
    inventory: finalization_inventory::Overlay,
    delivery: Option<Delivery>,
    outputs: Vec<Output>,
    completed: u64,
    #[cfg(all(
        any(test, feature = "native-finalization"),
        feature = "gc-queries",
        not(target_arch = "wasm32")
    ))]
    trial_eligibility: Option<EligibilityBinding>,
    #[cfg(all(feature = "native-finalization", not(target_arch = "wasm32")))]
    native_finalization: bool,
    live: bool,
}

struct Delivery {
    records: Delta,
    first_output: usize,
}

impl MemoryStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Verify the entire registration partition of the selected committed image.
    /// This host diagnostic reads held Values and uses exact companion and
    /// issuer probes. It does not open a guest writer or a transfer path.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn verify_finalization_registration_image(&self, head: &Head) -> Result<(), StoreError> {
        if head.format_version != super::FINALIZATION_CELLS_FORMAT {
            return Err(incompatible_format());
        }
        self.in_snapshot(head, |image| {
            verify_finalization_records(
                image
                    .records
                    .iter()
                    .map(|(key, record)| (key, record.as_slice())),
                |key| image.records.get(key).map(Vec::as_slice),
                |_| Ok(()),
            )
        })?
    }

    pub fn inject_fault(&self, fault: MemoryFault) {
        self.image.borrow_mut().fault = Some(fault);
    }

    #[cfg(all(test, feature = "gc-queries", not(target_arch = "wasm32")))]
    pub(crate) fn inject_stage_write_fault_at(&self, key: PointKey) {
        self.image.borrow_mut().collection_fault = Some(key);
    }

    /// Settle a simulated timeout by either publishing or dropping its prepared writes.
    /// Returns whether an attempt was pending.
    pub fn settle_pending(&self, publish: bool) -> bool {
        let mut image = self.image.borrow_mut();
        let Some(prepared) = image.pending.take() else {
            return false;
        };
        if publish {
            image.publish(prepared);
        } else {
            if registration_format(&prepared.head.format_version) {
                for key in prepared.records.keys() {
                    image.restore_finalization_token(key);
                }
            }
            #[cfg(all(
                any(test, feature = "native-finalization"),
                feature = "gc-queries",
                not(target_arch = "wasm32")
            ))]
            if let Some(mut state) = prepared.eligibility {
                state.undo.rollback(&mut state.history);
                image.restore_eligibility(state.history);
            }
        }
        image.writer = false;
        true
    }

    fn fail_stage_write(&self) -> Result<(), StoreError> {
        if self.image.borrow_mut().take_fault(MemoryFault::StageWrite) {
            return Err(problem(StoreErrorKind::Storage, "injected staging failure"));
        }
        Ok(())
    }

    fn in_snapshot<T>(
        &self,
        snapshot: &Head,
        read: impl FnOnce(&Image) -> T,
    ) -> Result<T, StoreError> {
        let image = self.image.borrow();
        if image.head.as_ref() != Some(snapshot) {
            return Err(problem(
                StoreErrorKind::Stale,
                "snapshot revision is no longer current",
            ));
        }
        if registration_format(&snapshot.format_version) && image.finalization_tokens.is_none() {
            return Err(incompatible_format());
        }
        Ok(read(&image))
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn verify_finalization_records<'a>(
    records: impl Iterator<Item = (&'a PointKey, &'a [u8])>,
    lookup: impl Fn(&PointKey) -> Option<&'a [u8]>,
    mut enrolled: impl FnMut(&PointKey) -> Result<(), StoreError>,
) -> Result<(), StoreError> {
    use crate::heap::weak_publication::{is_image_point, ImageProof};

    let mut proof = ImageProof::default();
    for (key, record) in records {
        if is_image_point(key, record) {
            proof.add(key.clone(), record)?;
            enrolled(key)?;
        }
    }
    proof.verify(
        |key, bound| match lookup(key) {
            Some(record) if record.len() > bound => Err(problem(
                StoreErrorKind::Corrupt,
                "finalization image point exceeds its bound",
            )),
            record => Ok(record.map(<[u8]>::to_vec)),
        },
        |key| Ok(lookup(key).map(<[u8]>::len)),
    )
}

impl Image {
    #[cfg(all(
        any(test, feature = "native-finalization"),
        feature = "gc-queries",
        not(target_arch = "wasm32")
    ))]
    fn restore_eligibility(&mut self, history: super::finalization_eligibility::history::History) {
        if self
            .head
            .as_ref()
            .is_some_and(|head| head.format_version == super::FINALIZATION_CLEANUP_FORMAT)
        {
            debug_assert!(self.eligibility.is_none());
            self.eligibility = Some(history);
        }
    }

    fn set_finalization_token(&mut self, key: &PointKey, present: bool) {
        let index = self
            .finalization_tokens
            .as_mut()
            .expect("selected finalization token index");
        if present {
            index.insert(key.clone());
        } else {
            index.remove(key);
        }
    }

    fn restore_finalization_token(&mut self, key: &PointKey) {
        if is_finalization_token(key) {
            self.set_finalization_token(key, self.records.contains_key(key));
        }
    }

    fn take_fault(&mut self, fault: MemoryFault) -> bool {
        if self.fault == Some(fault) {
            self.fault = None;
            return true;
        }
        false
    }

    fn publish(&mut self, prepared: Prepared) {
        let Prepared {
            head,
            records,
            outputs,
            retire,
            #[cfg(all(
                any(test, feature = "native-finalization"),
                feature = "gc-queries",
                not(target_arch = "wasm32")
            ))]
            eligibility,
            #[cfg(all(feature = "native-finalization", not(target_arch = "wasm32")))]
            native_finalization,
        } = prepared;
        #[cfg(all(feature = "native-finalization", not(target_arch = "wasm32")))]
        {
            self.native_finalization = native_finalization;
        }
        #[cfg(all(
            any(test, feature = "native-finalization"),
            feature = "gc-queries",
            not(target_arch = "wasm32")
        ))]
        if let Some(state) = eligibility {
            self.eligibility = Some(state.history);
        }
        for (key, value) in records {
            match value {
                Some(value) => self.records.insert(key, value),
                None => self.records.remove(&key),
            };
        }
        for revision in retire {
            self.batches.remove(&revision);
        }
        if !outputs.is_empty() {
            let records = outputs
                .into_iter()
                .enumerate()
                .map(|(ordinal, output)| OutboundRecord {
                    revision: head.revision.clone(),
                    ordinal: ordinal as u64,
                    tag: output.tag,
                    payload: output.payload,
                })
                .collect();
            self.batches.insert(head.revision.clone(), records);
        }
        self.revisions.insert(head.revision.clone());
        #[cfg(feature = "checkpoint-transfer")]
        self.history.insert(
            head.revision.clone(),
            super::transfer::HistoryEntry {
                head: head.clone(),
                parent: self.head.as_ref().map(|parent| parent.revision.clone()),
            },
        );
        self.head = Some(head);
        #[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
        {
            self.publication = Rc::new(());
        }
    }
}

impl Store for MemoryStore {
    type Group<'a> = MemoryGroup<'a>;

    fn snapshot(&self) -> Result<Option<Head>, StoreError> {
        let mut image = self.image.borrow_mut();
        if image.take_fault(MemoryFault::SnapshotRead) {
            return Err(problem(
                StoreErrorKind::Storage,
                "injected snapshot failure",
            ));
        }
        Ok(image.head.clone())
    }

    fn read(&self, snapshot: &Head, keys: &[PointKey]) -> Result<Vec<Option<Vec<u8>>>, StoreError> {
        self.in_snapshot(snapshot, |image| {
            keys.iter()
                .map(|key| image.records.get(key).cloned())
                .collect()
        })
    }

    fn batch(
        &self,
        snapshot: &Head,
        revision: &str,
    ) -> Result<Option<Vec<OutboundRecord>>, StoreError> {
        self.in_snapshot(snapshot, |image| image.batches.get(revision).cloned())
    }

    fn begin(&self, expected: Option<&str>) -> Result<Self::Group<'_>, StoreError> {
        let mut image = self.image.borrow_mut();
        if image.writer {
            return Err(problem(
                StoreErrorKind::Contention,
                "checkpoint writer is active",
            ));
        }
        if image.head.as_ref().map(|head| head.revision.as_str()) != expected {
            return Err(problem(
                StoreErrorKind::Conflict,
                "begin expected a different checkpoint",
            ));
        }
        let format = selected_format(image.head.as_ref());
        if registration_format(format)
            && (cfg!(target_arch = "wasm32") || image.finalization_tokens.is_none())
        {
            return Err(incompatible_format());
        }
        #[cfg(all(
            any(test, feature = "native-finalization"),
            feature = "gc-queries",
            not(target_arch = "wasm32")
        ))]
        if format == super::FINALIZATION_CLEANUP_FORMAT && image.eligibility.is_none() {
            return Err(incompatible_format());
        }
        #[cfg(all(feature = "native-finalization", not(target_arch = "wasm32")))]
        let trial_eligibility = if image.native_finalization {
            if format != super::FINALIZATION_CLEANUP_FORMAT {
                return Err(incompatible_format());
            }
            let history = image.eligibility.take().ok_or_else(incompatible_format)?;
            Some(Rc::new(RefCell::new(GroupEligibility {
                history,
                undo: Default::default(),
            })))
        } else {
            None
        };
        image.writer = true;
        Ok(MemoryGroup {
            store: self,
            expected: image.head.clone(),
            format,
            consumer_lineage: None,
            sealed: Delta::new(),
            #[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
            inventory: Default::default(),
            delivery: None,
            outputs: Vec::new(),
            completed: 0,
            #[cfg(all(feature = "native-finalization", not(target_arch = "wasm32")))]
            trial_eligibility,
            #[cfg(all(
                test,
                feature = "gc-queries",
                not(feature = "native-finalization"),
                not(target_arch = "wasm32")
            ))]
            trial_eligibility: None,
            #[cfg(all(feature = "native-finalization", not(target_arch = "wasm32")))]
            native_finalization: image.native_finalization,
            live: true,
        })
    }

    fn reconcile(&self, expected: Option<&str>, attempt: &str, settled: bool) -> Reconciliation {
        if !settled || self.image.borrow().pending.is_some() {
            return Reconciliation::Unresolved;
        }
        super::reconcile_head(self, expected, attempt)
    }
}

impl MemoryGroup<'_> {
    #[cfg(all(
        any(test, feature = "native-finalization"),
        feature = "gc-queries",
        not(target_arch = "wasm32")
    ))]
    pub(crate) fn current_trial_eligibility(&mut self) -> Result<EligibilityBinding, StoreError> {
        if let Some(binding) = self.trial_eligibility.as_ref() {
            self.check_trial_eligibility(binding)?;
            Ok(binding.clone())
        } else {
            self.bind_trial_eligibility()
        }
    }

    #[cfg(all(test, feature = "gc-queries", not(target_arch = "wasm32")))]
    pub(crate) fn completed_inputs(&self) -> u64 {
        self.completed
    }

    #[cfg(all(
        any(test, feature = "native-finalization"),
        feature = "gc-queries",
        not(target_arch = "wasm32")
    ))]
    pub(crate) fn bind_trial_eligibility(&mut self) -> Result<EligibilityBinding, StoreError> {
        self.check_eligibility_writer()?;
        if self.trial_eligibility.is_some() {
            return Err(problem(
                StoreErrorKind::Conflict,
                "eligibility history is already bound",
            ));
        }
        let mut state = GroupEligibility::default();
        if self.format == super::FINALIZATION_CLEANUP_FORMAT && self.expected.is_some() {
            state.history = self
                .store
                .image
                .borrow_mut()
                .eligibility
                .take()
                .ok_or_else(incompatible_format)?;
        }
        let binding = Rc::new(RefCell::new(state));
        self.trial_eligibility = Some(binding.clone());
        Ok(binding)
    }

    #[cfg(all(
        any(test, feature = "native-finalization"),
        feature = "gc-queries",
        not(target_arch = "wasm32")
    ))]
    pub(crate) fn check_trial_eligibility(
        &self,
        binding: &EligibilityBinding,
    ) -> Result<(), StoreError> {
        self.check_eligibility_writer()?;
        if !self
            .trial_eligibility
            .as_ref()
            .is_some_and(|owned| Rc::ptr_eq(owned, binding))
        {
            return Err(problem(
                StoreErrorKind::Conflict,
                "eligibility history belongs to another writer",
            ));
        }
        if self.completed == u64::MAX {
            return Err(problem(
                StoreErrorKind::Conflict,
                "group has too many deliveries",
            ));
        }
        Ok(())
    }

    #[cfg(all(
        any(test, feature = "native-finalization"),
        feature = "gc-queries",
        not(target_arch = "wasm32")
    ))]
    fn check_eligibility_writer(&self) -> Result<(), StoreError> {
        if !registration_format(self.format) {
            return Err(incompatible_format());
        }
        if !self.live || self.delivery.is_some() || self.store.image.borrow().pending.is_some() {
            return Err(problem(
                StoreErrorKind::Conflict,
                "eligibility history requires a quiescent writer",
            ));
        }
        Ok(())
    }

    #[cfg(all(
        any(test, feature = "native-finalization"),
        feature = "gc-queries",
        not(target_arch = "wasm32")
    ))]
    pub(crate) fn begin_trial_collection(
        &mut self,
        binding: &EligibilityBinding,
    ) -> Result<(), StoreError> {
        self.check_trial_eligibility(binding)?;
        self.begin_delivery()
    }

    #[cfg(all(
        any(test, feature = "native-finalization"),
        feature = "gc-queries",
        not(target_arch = "wasm32")
    ))]
    pub(crate) fn stage_trial_collection(&mut self, change: &Change) -> Result<(), StoreError> {
        let delivery = self
            .delivery
            .as_mut()
            .expect("no active collection delivery");
        // No base records have changed. Let the caller discard this delivery
        // on failure, including any temporary token index edits.
        Self::stage_records(
            self.store,
            self.format,
            &mut delivery.records,
            std::slice::from_ref(change),
        )?;
        #[cfg(test)]
        {
            let key = match change {
                Change::Put(key, _) | Change::Delete(key) => key,
            };
            let mut image = self.store.image.borrow_mut();
            if image.collection_fault.as_ref() == Some(key) {
                image.collection_fault = None;
                return Err(problem(
                    StoreErrorKind::Storage,
                    "injected collection staging failure",
                ));
            }
        }
        Ok(())
    }

    fn current_point_len(&self, key: &PointKey) -> Option<usize> {
        let image = self.store.image.borrow();
        match self
            .delivery
            .as_ref()
            .and_then(|delivery| delivery.records.get(key))
            .or_else(|| self.sealed.get(key))
        {
            Some(value) => value.as_ref().map(Vec::len),
            None => image.records.get(key).map(Vec::len),
        }
    }

    // Inspect the private outbox without publishing a successor fixture.
    #[cfg(all(test, feature = "gc-queries", not(target_arch = "wasm32")))]
    pub(crate) fn staged_outputs(&self) -> &[Output] {
        &self.outputs
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn sealed_record<'a>(&'a self, image: &'a Image, key: &PointKey) -> Option<&'a [u8]> {
        match self.sealed.get(key) {
            Some(value) => value.as_deref(),
            None => image.records.get(key).map(Vec::as_slice),
        }
    }

    #[cfg(all(test, feature = "gc-queries", not(target_arch = "wasm32")))]
    pub(crate) fn check_trial_points(&self) -> Result<(), StoreError> {
        assert_eq!(self.format, super::FINALIZATION_CLEANUP_FORMAT);
        assert!(self.delivery.is_none());
        self.check_trial_points_in(&self.store.image.borrow())
    }

    #[cfg(all(
        any(test, feature = "native-finalization"),
        feature = "gc-queries",
        not(target_arch = "wasm32")
    ))]
    fn check_trial_points_in(&self, image: &Image) -> Result<(), StoreError> {
        self.validate_profile_points(image)?;
        let state = self
            .trial_eligibility
            .as_ref()
            .ok_or_else(incompatible_format)?
            .borrow();
        use crate::heap::{finalization_cells::cell_key, ObjectId};
        // CLEANUP69-HISTORY-1: each independent change needs a corresponding
        // frame change. A transient addition and removal leave no net undo.
        for cell in state.undo.changed_cells(&state.history) {
            let key = cell_key(
                ObjectId::from_bytes(cell.owner.get().to_be_bytes()),
                cell.order.ordinal,
            );
            if !self.sealed.contains_key(&key) {
                return Err(problem(
                    StoreErrorKind::Corrupt,
                    "eligibility history edit has no registration change",
                ));
            }
        }
        crate::heap::weak_publication::eligibility::check_history(
            self.sealed.keys(),
            |key, limit| {
                let bytes = self.sealed_record(image, key);
                if bytes.is_some_and(|bytes| bytes.len() > limit) {
                    return Err(problem(
                        StoreErrorKind::Corrupt,
                        "oversized eligibility point",
                    ));
                }
                Ok(bytes.map(<[u8]>::to_vec))
            },
            state.history.collection(),
            |ordinal| Ok(state.history.pending(ordinal)),
        )
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn validate_profile_points(&self, image: &Image) -> Result<(), StoreError> {
        // req: ARRSEARCH65-STATE-1, NUMGLOBAL66-STATE-1
        if let Some(profile) = crate::program_wire::execution_profile_for_format(self.format) {
            let overlay = |key: &PointKey| self.sealed_record(image, key);
            let read = |key: &PointKey, limit: usize| {
                let value = overlay(key);
                if value.is_some_and(|bytes| bytes.len() > limit) {
                    return Err(problem(
                        StoreErrorKind::Corrupt,
                        "publication point exceeds its bound",
                    ));
                }
                Ok(value.map(<[u8]>::to_vec))
            };
            for (key, value) in &self.sealed {
                if let Some(value) = value {
                    crate::heap::profile_publication::validate_point(profile, key, value, read)?;
                } else if key.space == super::Space::Code
                    && crate::heap::profile_publication::checks_code_and_grants(profile)
                    && image.records.contains_key(key)
                {
                    return Err(problem(
                        StoreErrorKind::Corrupt,
                        "cannot remove published Code without retirement proof",
                    ));
                }
            }
            // req: WEAK67-DURABLE-1
            if profile.has_weak_collections() {
                use crate::heap::weak_publication::{summarize, validate};

                let delta: Vec<_> = self
                    .sealed
                    .iter()
                    .filter_map(|(key, value)| {
                        summarize(profile, key, value.as_deref()).map(|point| (key, point))
                    })
                    .collect();
                validate(
                    profile,
                    delta.iter().map(|(key, point)| (*key, point)),
                    read,
                    |key| Ok(overlay(key).map(<[u8]>::len)),
                    |key, limit| {
                        let value = image.records.get(key);
                        if value.is_some_and(|bytes| bytes.len() > limit) {
                            return Err(problem(
                                StoreErrorKind::Corrupt,
                                "committed publication point exceeds its bound",
                            ));
                        }
                        Ok(value.cloned())
                    },
                )?;
            }
        }
        Ok(())
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn validate_candidate_points(&self, image: &Image) -> Result<(), StoreError> {
        #[cfg(all(
            any(test, feature = "native-finalization"),
            feature = "gc-queries",
            not(target_arch = "wasm32")
        ))]
        if self.format == super::FINALIZATION_CLEANUP_FORMAT {
            return self.check_trial_points_in(image);
        }
        self.validate_profile_points(image)
    }

    /// Select the private native format for an empty checkpoint lineage.
    /// Heap operations and Script admission require their own authenticated tuple.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn select_finalization_cells_format(&mut self) -> Result<(), StoreError> {
        self.select_registration_format(super::FINALIZATION_CELLS_FORMAT)
    }

    #[cfg(all(test, feature = "gc-queries", not(target_arch = "wasm32")))]
    pub(crate) fn select_cleanup_trial(&mut self) -> Result<(), StoreError> {
        self.select_registration_format(super::FINALIZATION_CLEANUP_FORMAT)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn select_registration_format(&mut self, format: &'static str) -> Result<(), StoreError> {
        self.select_format(format)?;
        self.store
            .image
            .borrow_mut()
            .finalization_tokens
            .get_or_insert_with(BTreeSet::new);
        Ok(())
    }

    fn select_format(&mut self, format: &'static str) -> Result<(), StoreError> {
        self.assert_open();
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

    fn assert_open(&self) {
        assert!(self.live, "group is closed");
    }

    fn abort(&mut self) {
        if self.live {
            let mut image = self.store.image.borrow_mut();
            if registration_format(self.format) {
                for key in self.sealed.keys() {
                    image.restore_finalization_token(key);
                }
                if let Some(delivery) = &self.delivery {
                    for key in delivery.records.keys() {
                        image.restore_finalization_token(key);
                    }
                }
            }
            #[cfg(all(
                any(test, feature = "native-finalization"),
                feature = "gc-queries",
                not(target_arch = "wasm32")
            ))]
            if self.format == super::FINALIZATION_CLEANUP_FORMAT && self.trial_eligibility.is_some()
            {
                // An attempt can invalidate the group while still borrowing
                // its history. Keep the writer reserved until Drop returns it.
                self.live = false;
                return;
            }
            image.writer = false;
            self.live = false;
        }
    }

    fn stage_records(
        store: &MemoryStore,
        format: &str,
        delta: &mut Delta,
        changes: &[Change],
    ) -> Result<(), StoreError> {
        for change in changes {
            let (key, value) = match change {
                Change::Put(key, value) => (key, Some(value.clone())),
                Change::Delete(key) => (key, None),
            };
            let present = value.is_some();
            delta.insert(key.clone(), value);
            if registration_format(format) && is_finalization_token(key) {
                store
                    .image
                    .borrow_mut()
                    .set_finalization_token(key, present);
            }
            store.fail_stage_write()?;
        }
        Ok(())
    }
}

impl Drop for MemoryGroup<'_> {
    fn drop(&mut self) {
        // No call can be borrowing this group during destruction. A failed
        // call may already have closed the writer while unwinding its edits.
        #[cfg(all(
            any(test, feature = "native-finalization"),
            feature = "gc-queries",
            not(target_arch = "wasm32")
        ))]
        if let Some(binding) = self.trial_eligibility.take() {
            let mut state = binding.borrow_mut();
            std::mem::take(&mut state.undo).rollback(&mut state.history);
            if self.format == super::FINALIZATION_CLEANUP_FORMAT {
                let mut image = self.store.image.borrow_mut();
                image.restore_eligibility(std::mem::take(&mut state.history));
                if !self.live {
                    image.writer = false;
                }
            }
        }
        self.abort();
    }
}

impl StoreGroup for MemoryGroup<'_> {
    fn checkpoint_format(&self) -> &str {
        self.format
    }

    #[cfg(all(feature = "native-finalization", not(target_arch = "wasm32")))]
    fn enable_finalization_registry_format(&mut self) -> Result<(), StoreError> {
        if !self.live || self.delivery.is_some() {
            return Err(problem(
                StoreErrorKind::Conflict,
                "finalization format selection requires a quiescent writer",
            ));
        }
        if self.format != FORMAT || self.trial_eligibility.is_some() {
            return Err(incompatible_format());
        }
        self.select_registration_format(super::FINALIZATION_CLEANUP_FORMAT)?;
        self.bind_trial_eligibility()?;
        self.native_finalization = true;
        // Even a directly selected empty lineage must reopen with a quiescent queue.
        crate::heap::Heap::for_initialization(self).initialize_promise_queue()?;
        Ok(())
    }

    #[cfg(all(feature = "native-finalization", not(target_arch = "wasm32")))]
    fn native_finalization_enabled(&self) -> bool {
        self.native_finalization
    }

    #[cfg(all(feature = "native-finalization", not(target_arch = "wasm32")))]
    fn run_finalization_input(
        &mut self,
        input: crate::vm::FinalizationInput<'_>,
        budget: u64,
    ) -> Result<crate::vm::DeliveryProgress, StoreError> {
        if !self.native_finalization {
            return Err(incompatible_format());
        }
        crate::vm::dispatch_finalization(self, input, budget)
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
        !registration_format(self.format)
    }

    fn fail_group(&mut self) {
        self.abort();
    }

    fn consumer_lineage(&self) -> Option<[u8; 32]> {
        if self.live {
            self.consumer_lineage
        } else {
            None
        }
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

    fn enable_regexp_lookahead_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some()
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(REGEXP_LOOKAHEAD_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_string_code_units_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some()
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(STRING_CODE_UNITS_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }

    fn enable_bigint_primitive_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some()
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(BIGINT_PRIMITIVE_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_bigint_arithmetic_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some()
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(BIGINT_ARITHMETIC_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }

    fn enable_string_char_code_at_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some()
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(STRING_CHAR_CODE_AT_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }

    fn enable_array_callback_methods_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some()
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(ARRAY_CALLBACK_METHODS_CONSUMER_MESSAGE_DELIVERY_FORMAT)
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

    fn enable_typed_array_set_consumer_message_delivery_format(
        &mut self,
    ) -> Result<(), StoreError> {
        if self.delivery.is_some()
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(TYPED_ARRAY_SET_CONSUMER_MESSAGE_DELIVERY_FORMAT)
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
        self.select_format(NAMED_ASYNC_FUNCTIONS_CONSUMER_MESSAGE_DELIVERY_FORMAT)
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
        self.select_format(ARRAY_REDUCTION_CONSUMER_MESSAGE_DELIVERY_FORMAT)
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
        self.select_format(REGEXP_PROPERTIES_CONSUMER_MESSAGE_DELIVERY_FORMAT)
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
        self.select_format(STRING_FROM_CODE_POINT_CONSUMER_MESSAGE_DELIVERY_FORMAT)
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
        self.select_format(ARRAY_PROTOTYPE_TO_STRING_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_bigint_objects_consumer_message_delivery_format(&mut self) -> Result<(), StoreError> {
        if self.delivery.is_some()
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(BIGINT_OBJECTS_CONSUMER_MESSAGE_DELIVERY_FORMAT)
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
        self.select_format(BIGINT_COMPARISONS_CONSUMER_MESSAGE_DELIVERY_FORMAT)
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
        self.select_format(BIGINT_OPERATORS_CONSUMER_MESSAGE_DELIVERY_FORMAT)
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
        self.select_format(OBJECT_DESCRIPTORS_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_json_consumer_message_delivery_format(&mut self) -> Result<(), StoreError> {
        if self.delivery.is_some()
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(JSON_CONSUMER_MESSAGE_DELIVERY_FORMAT)
    }
    fn enable_proxy_consumer_message_delivery_format(&mut self) -> Result<(), StoreError> {
        if self.delivery.is_some()
            || self.expected.is_some()
            || !self.sealed.is_empty()
            || self.completed != 0
        {
            return Err(incompatible_format());
        }
        self.select_format(PROXY_CONSUMER_MESSAGE_DELIVERY_FORMAT)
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

    fn enable_regexp_lookahead_format(&mut self) -> Result<(), StoreError> {
        self.select_format(REGEXP_LOOKAHEAD_FORMAT)
    }
    fn enable_string_code_units_format(&mut self) -> Result<(), StoreError> {
        self.select_format(STRING_CODE_UNITS_FORMAT)
    }

    fn enable_bigint_primitive_format(&mut self) -> Result<(), StoreError> {
        self.select_format(BIGINT_PRIMITIVE_FORMAT)
    }
    fn enable_bigint_arithmetic_format(&mut self) -> Result<(), StoreError> {
        self.select_format(BIGINT_ARITHMETIC_FORMAT)
    }

    fn enable_string_char_code_at_format(&mut self) -> Result<(), StoreError> {
        self.select_format(STRING_CHAR_CODE_AT_FORMAT)
    }

    fn enable_array_callback_methods_format(&mut self) -> Result<(), StoreError> {
        self.select_format(ARRAY_CALLBACK_METHODS_FORMAT)
    }

    fn enable_large_byte_views_format(&mut self) -> Result<(), StoreError> {
        self.select_format(LARGE_BYTE_VIEWS_FORMAT)
    }

    fn enable_typed_array_set_format(&mut self) -> Result<(), StoreError> {
        self.select_format(TYPED_ARRAY_SET_FORMAT)
    }

    fn enable_named_async_functions_format(&mut self) -> Result<(), StoreError> {
        self.select_format(NAMED_ASYNC_FUNCTIONS_FORMAT)
    }
    fn enable_array_reduction_format(&mut self) -> Result<(), StoreError> {
        self.select_format(ARRAY_REDUCTION_FORMAT)
    }
    fn enable_regexp_properties_format(&mut self) -> Result<(), StoreError> {
        self.select_format(REGEXP_PROPERTIES_FORMAT)
    }
    fn enable_string_from_code_point_format(&mut self) -> Result<(), StoreError> {
        self.select_format(STRING_FROM_CODE_POINT_FORMAT)
    }
    fn enable_array_prototype_to_string_format(&mut self) -> Result<(), StoreError> {
        self.select_format(ARRAY_PROTOTYPE_TO_STRING_FORMAT)
    }
    fn enable_bigint_objects_format(&mut self) -> Result<(), StoreError> {
        self.select_format(BIGINT_OBJECTS_FORMAT)
    }
    fn enable_bigint_comparisons_format(&mut self) -> Result<(), StoreError> {
        self.select_format(BIGINT_COMPARISONS_FORMAT)
    }
    fn enable_bigint_operators_format(&mut self) -> Result<(), StoreError> {
        self.select_format(BIGINT_OPERATORS_FORMAT)
    }
    fn enable_object_descriptors_format(&mut self) -> Result<(), StoreError> {
        self.select_format(OBJECT_DESCRIPTORS_FORMAT)
    }
    fn enable_json_format(&mut self) -> Result<(), StoreError> {
        self.select_format(JSON_FORMAT)
    }
    fn enable_proxy_format(&mut self) -> Result<(), StoreError> {
        self.select_format(PROXY_FORMAT)
    }
    #[cfg(not(target_arch = "wasm32"))]
    fn enable_object_enumeration_format(&mut self) -> Result<(), StoreError> {
        self.select_format(super::OBJECT_ENUMERATION_FORMAT)
    }
    #[cfg(not(target_arch = "wasm32"))]
    fn enable_regexp_modifiers_format(&mut self) -> Result<(), StoreError> {
        self.select_format(super::REGEXP_MODIFIERS_FORMAT)
    }
    #[cfg(not(target_arch = "wasm32"))]
    fn enable_array_search_format(&mut self) -> Result<(), StoreError> {
        self.select_format(super::ARRAY_SEARCH_FORMAT)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn enable_numeric_globals_format(&mut self) -> Result<(), StoreError> {
        self.select_format(super::NUMERIC_GLOBALS_FORMAT)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn enable_weak_collections_format(&mut self) -> Result<(), StoreError> {
        self.select_format(super::WEAK_COLLECTIONS_FORMAT)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn enable_finalization_cells_format(&mut self) -> Result<(), StoreError> {
        self.select_finalization_cells_format()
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
        self.assert_open();
        assert!(self.delivery.is_none(), "delivery is active");
        let result = Self::stage_records(self.store, self.format, &mut self.sealed, changes);
        #[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
        if result.is_ok() && registration_format(self.format) {
            let image = self.store.image.borrow();
            for change in changes {
                let (key, present) = match change {
                    Change::Put(key, _) => (key, true),
                    Change::Delete(key) => (key, false),
                };
                self.inventory.edit(&image.records, key, present);
            }
        }
        if result.is_err() {
            self.abort();
        }
        result
    }

    fn begin_delivery(&mut self) -> Result<(), StoreError> {
        self.assert_open();
        assert!(self.delivery.is_none(), "delivery is active");
        self.delivery = Some(Delivery {
            records: Delta::new(),
            first_output: self.outputs.len(),
        });
        Ok(())
    }

    fn stage(&mut self, changes: &[Change], outputs: &[Output]) -> Result<(), StoreError> {
        self.assert_open();
        let delivery = self.delivery.as_mut().expect("no active delivery");
        let result = Self::stage_records(self.store, self.format, &mut delivery.records, changes);
        if result.is_err() {
            self.abort();
            return result;
        }
        for output in outputs {
            self.outputs.push(output.clone());
            if let Err(error) = self.store.fail_stage_write() {
                self.abort();
                return Err(error);
            }
        }
        Ok(())
    }

    fn read(&mut self, keys: &[PointKey]) -> Result<Vec<Option<Vec<u8>>>, StoreError> {
        self.assert_open();
        let image = self.store.image.borrow();
        Ok(keys
            .iter()
            .map(|key| {
                match self
                    .delivery
                    .as_ref()
                    .and_then(|delivery| delivery.records.get(key))
                    .or_else(|| self.sealed.get(key))
                {
                    Some(value) => value.clone(),
                    None => image.records.get(key).cloned(),
                }
            })
            .collect())
    }

    fn read_bounded(
        &mut self,
        key: &PointKey,
        max_bytes: usize,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        self.assert_open();
        let result = {
            let image = self.store.image.borrow();
            let value = match self
                .delivery
                .as_ref()
                .and_then(|delivery| delivery.records.get(key))
                .or_else(|| self.sealed.get(key))
            {
                Some(value) => value.as_ref(),
                None => image.records.get(key),
            };
            match value {
                Some(value) if value.len() > max_bytes => Err(problem(
                    StoreErrorKind::Corrupt,
                    "point record exceeds encoded length bound",
                )),
                value => Ok(value.cloned()),
            }
        };
        if result.is_err() {
            self.abort();
        }
        result
    }

    fn seek_finalization_token(
        &mut self,
        range: &super::FinalizationTokenRange,
        after: Option<core::num::NonZeroU64>,
    ) -> Result<Option<super::FinalizationTokenIndexHit>, StoreError> {
        self.assert_open();
        if !registration_format(self.format) || cfg!(target_arch = "wasm32") {
            return Err(incompatible_format());
        }
        let after = after.map(|cell| range.index_key(cell));
        let result = (|| {
            let image = self.store.image.borrow();
            let bounds = (
                after.as_ref().map_or(Included(range.start()), Excluded),
                Excluded(range.end()),
            );
            let index = image
                .finalization_tokens
                .as_ref()
                .expect("selected finalization token index");
            let Some(key) = index.range(bounds).next() else {
                return Ok(None);
            };
            let marker = match self
                .delivery
                .as_ref()
                .and_then(|delivery| delivery.records.get(key))
                .or_else(|| self.sealed.get(key))
            {
                Some(value) => value.as_ref(),
                None => image.records.get(key),
            };
            let marker = marker.filter(|marker| marker.len() == TOKEN_INDEX_MARKER.len());
            match marker {
                Some(marker) if key.key.len() == range.index_key_width() => {
                    super::FinalizationTokenIndexHit::from_bounded_row(
                        range,
                        key.clone(),
                        marker.clone(),
                    )
                    .map(Some)
                }
                _ => Err(problem(
                    StoreErrorKind::Corrupt,
                    "invalid finalization token index width",
                )),
            }
        })();
        if result.is_err() {
            self.abort();
        }
        result
    }

    fn read_finalization_owner_len(
        &mut self,
        owner: core::num::NonZeroU64,
    ) -> Result<Option<usize>, StoreError> {
        self.assert_open();
        if !registration_format(self.format) || cfg!(target_arch = "wasm32") {
            return Err(incompatible_format());
        }
        let key = crate::heap::finalization_cells::owner_state_key(owner.into());
        Ok(self.current_point_len(&key))
    }

    fn read_finalization_held_len(&mut self, key: &PointKey) -> Result<Option<usize>, StoreError> {
        self.assert_open();
        if !registration_format(self.format) || cfg!(target_arch = "wasm32") {
            return Err(incompatible_format());
        }
        if key.space != super::Space::Heap || decode_cell_key(&key.key, HELD).is_err() {
            self.abort();
            return Err(problem(
                StoreErrorKind::Corrupt,
                "invalid finalization held key",
            ));
        }
        Ok(self.current_point_len(key))
    }

    fn read_bounded_with(
        &mut self,
        key: &PointKey,
        max_bytes: usize,
        approve: &mut dyn FnMut(&[u8]) -> bool,
    ) -> Result<super::PrecopyRead, StoreError> {
        use super::PrecopyRead;

        self.assert_open();
        let result = {
            let image = self.store.image.borrow();
            let value = match self
                .delivery
                .as_ref()
                .and_then(|delivery| delivery.records.get(key))
                .or_else(|| self.sealed.get(key))
            {
                Some(value) => value.as_ref(),
                None => image.records.get(key),
            };
            match value {
                None => Ok(PrecopyRead::Missing),
                Some(value) if value.len() > max_bytes => Err(problem(
                    StoreErrorKind::Corrupt,
                    "point record exceeds encoded length bound",
                )),
                Some(value) if approve(value) => Ok(PrecopyRead::Present(value.clone())),
                Some(_) => Ok(PrecopyRead::Refused),
            }
        };
        if result.is_err() {
            self.abort();
        }
        result
    }

    fn read_artifact_len(
        &mut self,
        key: &PointKey,
        max_bytes: usize,
    ) -> Result<Option<usize>, StoreError> {
        self.assert_open();
        let result = validate_artifact_key(key).and_then(|()| {
            let image = self.store.image.borrow();
            let value = match self
                .delivery
                .as_ref()
                .and_then(|delivery| delivery.records.get(key))
                .or_else(|| self.sealed.get(key))
            {
                Some(value) => value.as_ref(),
                None => image.records.get(key),
            };
            bounded_artifact_len(value.map(Vec::len), max_bytes)
        });
        if result.is_err() {
            self.abort();
        }
        result
    }

    fn finish_delivery(&mut self) -> Result<(), StoreError> {
        self.assert_open();
        let Some(completed) = self.completed.checked_add(1) else {
            self.abort();
            return Err(problem(
                StoreErrorKind::Storage,
                "group has too many deliveries",
            ));
        };
        let delivery = self.delivery.take().expect("no active delivery");
        // The writer stays exclusive. Move each point into the sealed
        // overlay with its inventory update before advancing the frontier.
        #[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
        let base = registration_format(self.format).then(|| self.store.image.borrow());
        for (key, value) in delivery.records {
            #[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
            if let Some(image) = &base {
                self.inventory.edit(&image.records, &key, value.is_some());
            }
            self.sealed.insert(key, value);
        }
        self.completed = completed;
        Ok(())
    }

    fn discard_delivery(&mut self) -> Result<(), StoreError> {
        self.assert_open();
        let delivery = self.delivery.take().expect("no active delivery");
        if registration_format(self.format) {
            let mut image = self.store.image.borrow_mut();
            for key in delivery
                .records
                .keys()
                .filter(|key| is_finalization_token(key))
            {
                match self.sealed.get(key) {
                    Some(value) => image.set_finalization_token(key, value.is_some()),
                    None => image.restore_finalization_token(key),
                }
            }
        }
        self.outputs.truncate(delivery.first_output);
        Ok(())
    }

    fn discard(self) -> Result<(), StoreError> {
        Ok(())
    }

    fn commit(self, next: NextHead, retire: &[String]) -> Publication {
        #[cfg(all(feature = "native-finalization", not(target_arch = "wasm32")))]
        if self.native_finalization {
            if !self.live || self.delivery.is_some() || self.store.image.borrow().pending.is_some()
            {
                return Publication::Conflict;
            }
            return self.commit_candidate(next, retire);
        }
        self.assert_open();
        #[cfg(all(
            any(test, feature = "native-finalization"),
            feature = "gc-queries",
            not(target_arch = "wasm32")
        ))]
        if self.trial_eligibility.is_some() || self.format == super::FINALIZATION_CLEANUP_FORMAT {
            return Publication::Failed(incompatible_format());
        }
        self.commit_candidate(next, retire)
    }
}

impl MemoryGroup<'_> {
    #[cfg(all(test, feature = "gc-queries", not(target_arch = "wasm32")))]
    pub(crate) fn commit_cleanup_trial(self, next: NextHead, retire: &[String]) -> Publication {
        if self.format != super::FINALIZATION_CLEANUP_FORMAT || self.trial_eligibility.is_none() {
            return Publication::Failed(incompatible_format());
        }
        if !self.live || self.delivery.is_some() {
            return Publication::Conflict;
        }
        self.commit_candidate(next, retire)
    }

    fn commit_candidate(mut self, next: NextHead, retire: &[String]) -> Publication {
        assert!(self.delivery.is_none(), "delivery is active");
        let mut image = self.store.image.borrow_mut();
        if image.head != self.expected {
            return Publication::Conflict;
        }
        if next.format_version != self.checkpoint_format()
            || next.revision.is_empty()
            || image.revisions.contains(&next.revision)
            || retire.contains(&next.revision)
        {
            return Publication::Failed(problem(
                StoreErrorKind::Storage,
                "invalid publication metadata",
            ));
        }
        if image.take_fault(MemoryFault::Contention) {
            return Publication::Contention(problem(
                StoreErrorKind::Contention,
                "injected publication contention",
            ));
        }
        if image.take_fault(MemoryFault::BeforePublication) {
            return Publication::Failed(problem(
                StoreErrorKind::Storage,
                "injected failure before publication",
            ));
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Err(error) = self.validate_candidate_points(&image) {
            return Publication::Failed(error);
        }
        // req: REGUESTSCOPE-STATE-1
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(profile) = crate::program_wire::execution_profile_for_format(self.format)
            .filter(|profile| profile.includes(crate::compiler::ScriptProfile::RegExpModifiers64))
        {
            if let Err(error) = crate::heap::regexp::validate_memory_publication(
                profile,
                &image.records,
                &self.sealed,
            ) {
                return Publication::Failed(error);
            }
        }
        let checkpoint = Checkpoint {
            revision: next.revision.clone(),
            format_version: next.format_version.clone(),
        };
        let initial = self
            .expected
            .as_ref()
            .map_or("0", |head| head.frontier.as_str());
        let prepared = Prepared {
            head: Head {
                revision: next.revision,
                format_version: next.format_version,
                frontier: add_frontier(initial, self.completed),
                consumer: next.consumer,
            },
            records: std::mem::take(&mut self.sealed),
            outputs: std::mem::take(&mut self.outputs),
            retire: retire.to_vec(),
            #[cfg(all(
                any(test, feature = "native-finalization"),
                feature = "gc-queries",
                not(target_arch = "wasm32")
            ))]
            eligibility: self
                .trial_eligibility
                .take()
                .map(|binding| std::mem::take(&mut *binding.borrow_mut())),
            #[cfg(all(feature = "native-finalization", not(target_arch = "wasm32")))]
            native_finalization: self.native_finalization,
        };
        if image.take_fault(MemoryFault::PendingPublication) {
            image.pending = Some(prepared);
            self.live = false;
            return Publication::Indeterminate(problem(
                StoreErrorKind::Storage,
                "publication is still pending",
            ));
        }
        image.publish(prepared);
        if image.take_fault(MemoryFault::LostAcknowledgement) {
            return Publication::Indeterminate(problem(
                StoreErrorKind::Storage,
                "publication acknowledgement was lost",
            ));
        }
        Publication::Committed(checkpoint)
    }
}

#[cfg(feature = "checkpoint-transfer")]
impl MemoryStore {
    /// Export from an isolated fixture after stopping execution and dispatch.
    pub fn export_checkpoint(
        &self,
        lineage: &str,
    ) -> Result<super::transfer::LogicalCheckpoint, StoreError> {
        let image = self.image.borrow();
        if image.writer || image.pending.is_some() {
            return Err(problem(
                StoreErrorKind::Contention,
                "source has active work",
            ));
        }
        let head = image.head.clone().ok_or_else(|| {
            problem(
                StoreErrorKind::Storage,
                "source has no committed checkpoint",
            )
        })?;
        if registration_format(&head.format_version) {
            return Err(incompatible_format());
        }
        if matches!(
            head.format_version.as_str(),
            super::OBJECT_ENUMERATION_FORMAT
                | super::REGEXP_MODIFIERS_FORMAT
                | super::ARRAY_SEARCH_FORMAT
                | super::NUMERIC_GLOBALS_FORMAT
                | super::WEAK_COLLECTIONS_FORMAT
        ) {
            return Err(problem(
                StoreErrorKind::UnsupportedFormat,
                "This native development profile does not support transfer",
            ));
        }
        let checkpoint = super::transfer::LogicalCheckpoint {
            lineage: lineage.into(),
            head,
            points: image.records.clone(),
            history: image.history.clone(),
            batches: image.batches.clone(),
        };
        checkpoint.validate_consumer_records(lineage)?;
        checkpoint.validate_generator_export()?;
        Ok(checkpoint)
    }

    /// Construct a fresh inactive fixture. The trusted caller authorizes lineage
    /// handoff before calling the transfer decoder.
    pub fn from_checkpoint(checkpoint: super::transfer::LogicalCheckpoint) -> Self {
        Self {
            image: Rc::new(RefCell::new(Image {
                head: Some(checkpoint.head),
                records: checkpoint.points,
                revisions: checkpoint.history.keys().cloned().collect(),
                history: checkpoint.history,
                batches: checkpoint.batches,
                ..Image::default()
            })),
        }
    }
}
