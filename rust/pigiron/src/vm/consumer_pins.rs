//! Trusted enrollment and retained intrinsic resolver authority.

use std::num::{NonZeroU128, NonZeroU64};

use pigiron_consumer_pin_codec::{
    decode_issued, decode_lineage, decode_pin, encode_issued, encode_lineage, encode_pin, pin_key,
    PinRecord, ResolverKind as PinKind, ISSUED_KEY, LINEAGE_KEY,
};

use crate::{
    heap::{
        compartment_key,
        promise::{ResolverKind, ResolverSlots},
        Heap, ObjectId, OwnProperty, Value, MAX_STRING_UNITS,
    },
    store::{
        problem, Change, ConsumerEnrollment, Head, PointKey, Space, Store, StoreError,
        StoreErrorKind, StoreGroup,
    },
};

use super::{corrupt, global_identity_key};

/// A lineage enrolled independently of external reply data and checkpoint contents.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Lineage([u8; 32]);

impl Lineage {
    pub const fn new(id: [u8; 32]) -> Self {
        Self(id)
    }
}

/// A compartment trusted by the embedding to select replies for its lineage.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Origin {
    lineage: Lineage,
    compartment: u64,
}

impl Origin {
    pub const fn new(lineage: Lineage, compartment: u64) -> Self {
        Self {
            lineage,
            compartment,
        }
    }
}

/// A fresh 128-bit secret sampled by the trusted embedding for one retain attempt.
pub struct PinEntropy([u8; 16]);

impl PinEntropy {
    pub const fn new(secret: [u8; 16]) -> Self {
        Self(secret)
    }
}

/// Invocation authority. The embedding can persist its fixed 64-byte representation.
#[derive(Clone, Eq, PartialEq)]
pub struct PinToken {
    lineage: Lineage,
    serial: NonZeroU128,
    secret: [u8; 16],
}

impl PinToken {
    pub fn from_bytes(bytes: [u8; 64]) -> Option<Self> {
        Some(Self {
            lineage: Lineage(bytes[..32].try_into().ok()?),
            serial: NonZeroU128::new(u128::from_be_bytes(bytes[32..48].try_into().ok()?))?,
            secret: bytes[48..].try_into().ok()?,
        })
    }

    pub fn to_bytes(&self) -> [u8; 64] {
        let mut bytes = [0; 64];
        bytes[..32].copy_from_slice(&self.lineage.0);
        bytes[32..48].copy_from_slice(&self.serial.get().to_be_bytes());
        bytes[48..].copy_from_slice(&self.secret);
        bytes
    }
}

/// A provisional receipt for one issuance attempt. It exposes only the serial.
pub struct PendingPin {
    origin: Origin,
    serial: NonZeroU128,
    secret: [u8; 16],
    attempt: String,
}

impl PendingPin {
    /// Record this serial with the trusted origin in consumer checkpoint metadata.
    pub fn serial(&self) -> NonZeroU128 {
        self.serial
    }

    /// Materialize authority from the committed head of this attempt.
    /// The caller reconciles indeterminate publication before using the receipt.
    pub fn recover(
        &self,
        store: &impl Store,
        head: &Head,
        origin: Origin,
    ) -> Result<Option<PinToken>, StoreError> {
        if origin != self.origin || head.revision != self.attempt {
            return Ok(None);
        }
        let mut group = open_consumer(store, head, origin.lineage)?;
        let token = PinToken {
            lineage: origin.lineage,
            serial: self.serial,
            secret: self.secret,
        };
        let Some(pin) = read_pin(&mut group, origin, &token)? else {
            return Ok(None);
        };
        check_live_pin(&mut group, &pin)?;
        Ok(Some(token))
    }
}

fn root(key: &[u8]) -> PointKey {
    PointKey {
        space: Space::Root,
        key: key.to_vec(),
    }
}

fn require_format(format: &str) -> Result<(), StoreError> {
    if crate::store::consumer_format(format).is_some() {
        Ok(())
    } else {
        Err(problem(
            StoreErrorKind::UnsupportedFormat,
            "consumer pin format required",
        ))
    }
}

fn consumer_enrollment(group: &impl StoreGroup) -> Result<Lineage, StoreError> {
    if !group.supports_consumer_message_delivery() {
        return Err(crate::store::incompatible_format());
    }
    require_format(group.checkpoint_format())?;
    group.consumer_lineage().map(Lineage).ok_or_else(|| {
        problem(
            StoreErrorKind::UnsupportedFormat,
            "consumer group has no verified enrollment",
        )
    })
}

fn finish_administration<T>(
    group: &mut impl StoreGroup,
    result: Result<T, StoreError>,
) -> Result<T, StoreError> {
    if let Err(error) = &result {
        match error.kind {
            StoreErrorKind::Conflict | StoreErrorKind::UnsupportedFormat => {}
            _ => group.fail_group(),
        }
    }
    result
}

fn read_lineage(group: &mut impl StoreGroup) -> Result<Lineage, StoreError> {
    group
        .read_bounded(&root(LINEAGE_KEY), 33)?
        .as_deref()
        .and_then(decode_lineage)
        .map(Lineage)
        .ok_or_else(|| corrupt("missing or malformed consumer lineage"))
}

fn read_issued(group: &mut impl StoreGroup) -> Result<u128, StoreError> {
    group
        .read_bounded(&root(ISSUED_KEY), 17)?
        .as_deref()
        .and_then(decode_issued)
        .ok_or_else(|| corrupt("missing or malformed consumer issuance mark"))
}

/// Initialize a fresh group before provisioning any compartments.
pub fn initialize_consumer(
    group: &mut impl StoreGroup,
    enrollment: Lineage,
) -> Result<(), StoreError> {
    initialize_consumer_for_profile(
        group,
        enrollment,
        crate::program_wire::ScriptProfile::Exponentiation,
    )
}

/// Initialize retained consumer invocation for a registered base Script profile.
pub fn initialize_consumer_for_profile(
    group: &mut impl StoreGroup,
    enrollment: Lineage,
    profile: crate::program_wire::ScriptProfile,
) -> Result<(), StoreError> {
    use crate::program_wire::ScriptProfile;

    if !group.supports_consumer_message_delivery() {
        return Err(crate::store::incompatible_format());
    }
    match profile {
        ScriptProfile::Exponentiation => group.enable_consumer_message_delivery_format()?,
        ScriptProfile::Bitwise => group.enable_bitwise_consumer_message_delivery_format()?,
        ScriptProfile::BoxedScalars => {
            group.enable_boxed_scalars_consumer_message_delivery_format()?
        }
        ScriptProfile::DurableSet => group.enable_durable_set_consumer_message_delivery_format()?,
        ScriptProfile::SetComposition => {
            group.enable_set_composition_consumer_message_delivery_format()?
        }
        ScriptProfile::NativeErrors => {
            group.enable_native_errors_consumer_message_delivery_format()?
        }
        ScriptProfile::AggregateError => {
            group.enable_aggregate_error_consumer_message_delivery_format()?
        }
        ScriptProfile::Generators => group.enable_generators_consumer_message_delivery_format()?,
        ScriptProfile::PromiseCombinators => {
            group.enable_promise_combinators_consumer_message_delivery_format()?
        }
        ScriptProfile::TemplateLiterals => {
            group.enable_template_literals_consumer_message_delivery_format()?
        }
        ScriptProfile::Uint8ArrayIteration => {
            group.enable_uint8array_iteration_consumer_message_delivery_format()?
        }
        ScriptProfile::BaseClasses => {
            group.enable_base_classes_consumer_message_delivery_format()?
        }
        ScriptProfile::NewTarget => group.enable_new_target_consumer_message_delivery_format()?,
        ScriptProfile::DerivedClasses => {
            group.enable_derived_classes_consumer_message_delivery_format()?
        }
        ScriptProfile::ReflectCall => {
            group.enable_reflect_call_consumer_message_delivery_format()?
        }
        ScriptProfile::ArgumentsObject => {
            group.enable_arguments_object_consumer_message_delivery_format()?
        }
        ScriptProfile::PublicClassElements => {
            group.enable_public_class_elements_consumer_message_delivery_format()?
        }
        ScriptProfile::PrivateClassElements => {
            group.enable_private_class_elements_consumer_message_delivery_format()?
        }
        ScriptProfile::OptionalChainsAndLogicalAssignment => group
            .enable_optional_chains_and_logical_assignment_consumer_message_delivery_format()?,
        ScriptProfile::AsyncIteration => {
            group.enable_async_iteration_consumer_message_delivery_format()?
        }
        ScriptProfile::AsyncGenerators => {
            group.enable_async_generators_consumer_message_delivery_format()?
        }
        ScriptProfile::AssignmentPatterns => {
            group.enable_assignment_patterns_consumer_message_delivery_format()?
        }
        ScriptProfile::RegExp43 => group.enable_regexp_consumer_message_delivery_format()?,
        ScriptProfile::RegExpLookahead44 => {
            group.enable_regexp_lookahead_consumer_message_delivery_format()?
        }
        ScriptProfile::StringCodeUnits45 => {
            group.enable_string_code_units_consumer_message_delivery_format()?
        }
        ScriptProfile::BigIntPrimitive46 => {
            group.enable_bigint_primitive_consumer_message_delivery_format()?
        }
        ScriptProfile::BigIntArithmetic47 => {
            group.enable_bigint_arithmetic_consumer_message_delivery_format()?
        }
        ScriptProfile::StringCharCodeAt48 => {
            group.enable_string_char_code_at_consumer_message_delivery_format()?
        }
        ScriptProfile::ArrayCallbackMethods49 => {
            group.enable_array_callback_methods_consumer_message_delivery_format()?
        }
        ScriptProfile::LargeByteViews50 => {
            group.enable_large_byte_views_consumer_message_delivery_format()?
        }
        ScriptProfile::TypedArraySet51 => {
            group.enable_typed_array_set_consumer_message_delivery_format()?
        }
        ScriptProfile::NamedAsyncFunctions52 => {
            group.enable_named_async_functions_consumer_message_delivery_format()?
        }
        ScriptProfile::ArrayReduction53 => {
            group.enable_array_reduction_consumer_message_delivery_format()?
        }
        ScriptProfile::RegExpProperties54 => {
            group.enable_regexp_properties_consumer_message_delivery_format()?
        }
        ScriptProfile::StringFromCodePoint55 => {
            group.enable_string_from_code_point_consumer_message_delivery_format()?
        }
        ScriptProfile::ArrayPrototypeToString56 => {
            group.enable_array_prototype_to_string_consumer_message_delivery_format()?
        }
        ScriptProfile::BigIntObjects57 => {
            group.enable_bigint_objects_consumer_message_delivery_format()?
        }
        ScriptProfile::BigIntComparisons58 => {
            group.enable_bigint_comparisons_consumer_message_delivery_format()?
        }
        ScriptProfile::BigIntOperators59 => {
            group.enable_bigint_operators_consumer_message_delivery_format()?
        }
        ScriptProfile::ObjectDescriptors60 => {
            group.enable_object_descriptors_consumer_message_delivery_format()?
        }
        ScriptProfile::Json61 => group.enable_json_consumer_message_delivery_format()?,
        ScriptProfile::Proxy62 => group.enable_proxy_consumer_message_delivery_format()?,
        _ => return Err(crate::store::incompatible_format()),
    }
    let result = (|| {
        Heap::for_initialization(group).initialize_promise_queue()?;
        group.stage_group(&[
            Change::Put(root(LINEAGE_KEY), encode_lineage(&enrollment.0).to_vec()),
            Change::Put(root(ISSUED_KEY), encode_issued(0).to_vec()),
        ])?;
        group.bind_consumer_lineage(ConsumerEnrollment::new(enrollment.0))
    })();
    finish_administration(group, result)
}

/// Open the specified authoritative committed revision and check protected enrollment.
pub fn open_consumer<'a, S: Store>(
    store: &'a S,
    head: &Head,
    enrollment: Lineage,
) -> Result<S::Group<'a>, StoreError> {
    open_enrolled(store, head, enrollment).map(|(group, _)| group)
}

fn open_enrolled<'a, S: Store>(
    store: &'a S,
    head: &Head,
    enrollment: Lineage,
) -> Result<(S::Group<'a>, u128), StoreError> {
    require_format(&head.format_version)?;
    let mut group = store.begin(Some(&head.revision))?;
    if group.checkpoint_format() != head.format_version {
        return Err(crate::store::incompatible_format());
    }
    let actual = read_lineage(&mut group)?;
    let issued = read_issued(&mut group)?;
    if actual != enrollment {
        return Err(problem(
            StoreErrorKind::Conflict,
            "consumer enrollment does not match lineage",
        ));
    }
    group.bind_consumer_lineage(ConsumerEnrollment::new(enrollment.0))?;
    Ok((group, issued))
}

fn check_issued(serial: NonZeroU128, issued: u128) -> Result<(), StoreError> {
    if serial.get() > issued {
        return Err(corrupt("live consumer pin exceeds issuance mark"));
    }
    Ok(())
}

pub(super) fn check_dispatch(
    group: &mut impl StoreGroup,
    origin: Origin,
    token: &PinToken,
) -> Result<bool, StoreError> {
    let enrollment = consumer_enrollment(group)?;
    Ok(origin.lineage == token.lineage && origin.lineage == enrollment)
}

fn read_record(
    group: &mut impl StoreGroup,
    serial: NonZeroU128,
) -> Result<Option<PinRecord>, StoreError> {
    group
        .read_bounded(&root(&pin_key(serial)), 42)?
        .as_deref()
        .map(|bytes| decode_pin(bytes).ok_or_else(|| corrupt("malformed consumer pin")))
        .transpose()
}

pub(super) fn read_pin(
    group: &mut impl StoreGroup,
    origin: Origin,
    token: &PinToken,
) -> Result<Option<PinRecord>, StoreError> {
    let matched = read_record(group, token.serial)?
        .filter(|pin| pin.origin == origin.compartment && pin.secret == token.secret);
    if matched.is_some() {
        check_issued(token.serial, read_issued(group)?)?;
    }
    Ok(matched)
}

pub(super) fn check_global(
    heap: &mut Heap<'_, impl StoreGroup>,
    compartment: u64,
) -> Result<Option<ObjectId>, StoreError> {
    let Some(bytes) = heap
        .group()
        .read_bounded(&compartment_key(compartment), 8)?
    else {
        return Ok(None);
    };
    let id = ObjectId::read(&bytes)?;
    if !heap.is_bare_ordinary(id)?
        || heap
            .group()
            .read_bounded(&global_identity_key(id), 1)?
            .as_deref()
            != Some(&[1])
    {
        return Err(corrupt("invalid consumer compartment global brand"));
    }
    Ok(Some(id))
}

fn pin_kind(kind: ResolverKind) -> PinKind {
    match kind {
        ResolverKind::Resolve => PinKind::Resolve,
        ResolverKind::Reject => PinKind::Reject,
    }
}

pub(super) fn check_target(
    heap: &mut Heap<'_, impl StoreGroup>,
    pin: &PinRecord,
) -> Result<ResolverSlots, StoreError> {
    let target = ObjectId::from_bytes(pin.target.get().to_be_bytes());
    let slots = heap
        .intrinsic_resolver_slots(target)?
        .ok_or_else(|| corrupt("consumer pin does not target a resolver"))?;
    if slots.home.0 != pin.home || pin_kind(slots.kind) != pin.kind {
        return Err(corrupt(
            "consumer pin kind or home differs from resolver slots",
        ));
    }
    Ok(slots)
}

pub(super) fn check_promise_and_gate(
    heap: &mut Heap<'_, impl StoreGroup>,
    slots: ResolverSlots,
) -> Result<(), StoreError> {
    heap.promise_state(slots.promise)?;
    heap.read_resolver_gate(slots.gate)?;
    Ok(())
}

pub(crate) fn check_live_pin(
    group: &mut impl StoreGroup,
    pin: &PinRecord,
) -> Result<(), StoreError> {
    let mut heap = Heap::new(group);
    check_global(&mut heap, pin.origin)?.ok_or_else(|| corrupt("missing consumer pin origin"))?;
    let slots = check_target(&mut heap, pin)?;
    check_promise_and_gate(&mut heap, slots)?;
    check_global(&mut heap, pin.home)?.ok_or_else(|| corrupt("missing consumer pin home"))?;
    Ok(())
}

/// Retain the intrinsic resolver in an own global data property at a safe point.
/// Use the prospective publication revision for `attempt`.
/// A malformed selected record or storage failure invalidates the group.
pub fn retain_resolver(
    group: &mut impl StoreGroup,
    origin: Origin,
    own_global_name: &[u16],
    entropy: PinEntropy,
    attempt: &str,
) -> Result<Option<PendingPin>, StoreError> {
    if consumer_enrollment(group)? != origin.lineage {
        return Err(problem(
            StoreErrorKind::Conflict,
            "consumer origin does not match enrollment",
        ));
    }
    let result = retain(group, origin, own_global_name, entropy, attempt);
    finish_administration(group, result)
}

fn retain(
    group: &mut impl StoreGroup,
    origin: Origin,
    own_global_name: &[u16],
    entropy: PinEntropy,
    attempt: &str,
) -> Result<Option<PendingPin>, StoreError> {
    if own_global_name.len() > MAX_STRING_UNITS {
        return Ok(None);
    }
    let mut heap = Heap::new(group);
    let Some(global) = check_global(&mut heap, origin.compartment)? else {
        return Ok(None);
    };
    let target = match heap.own_property(global, own_global_name)? {
        Some(
            OwnProperty::Data(Value::Object(target))
            | OwnProperty::DataDescriptor {
                value: Value::Object(target),
                ..
            },
        ) => target,
        Some(OwnProperty::FunctionMetadata(_)) => {
            return Err(corrupt("function metadata on consumer compartment global"));
        }
        _ => return Ok(None),
    };
    let Some(slots) = heap.intrinsic_resolver_slots(target)? else {
        return Ok(None);
    };
    check_promise_and_gate(&mut heap, slots)?;
    check_global(&mut heap, slots.home.0)?.ok_or_else(|| corrupt("missing consumer pin home"))?;
    let target = NonZeroU64::new(u64::from_be_bytes(target.to_bytes()))
        .ok_or_else(|| corrupt("zero resolver identity"))?;
    let serial = read_issued(group)?
        .checked_add(1)
        .and_then(NonZeroU128::new)
        .ok_or_else(|| {
            problem(
                StoreErrorKind::Conflict,
                "consumer pin serial range exhausted",
            )
        })?;
    let key = root(&pin_key(serial));
    if group.read_bounded(&key, 42)?.is_some() {
        return Err(corrupt("next consumer pin serial is occupied"));
    }
    let record = PinRecord {
        origin: origin.compartment,
        secret: entropy.0,
        target,
        home: slots.home.0,
        kind: pin_kind(slots.kind),
    };
    group.stage_group(&[
        Change::Put(root(ISSUED_KEY), encode_issued(serial.get()).to_vec()),
        Change::Put(key, encode_pin(&record).to_vec()),
    ])?;
    Ok(Some(PendingPin {
        origin,
        serial,
        secret: entropy.0,
        attempt: attempt.to_owned(),
    }))
}

/// Stage removal of a matching pin. The group must be at a safe point.
pub fn release_resolver(
    group: &mut impl StoreGroup,
    origin: Origin,
    token: &PinToken,
) -> Result<bool, StoreError> {
    let result = release(group, origin, token);
    finish_administration(group, result)
}

fn release(
    group: &mut impl StoreGroup,
    origin: Origin,
    token: &PinToken,
) -> Result<bool, StoreError> {
    if !check_dispatch(group, origin, token)? {
        return Ok(false);
    }
    let Some(pin) = read_pin(group, origin, token)? else {
        return Ok(false);
    };
    check_live_pin(group, &pin)?;
    group.stage_group(&[Change::Delete(root(&pin_key(token.serial)))])?;
    Ok(true)
}

/// Recover a live pin whose serial and origin were obtained from committed consumer metadata.
/// The trusted embedding independently supplies the enrolled lineage in `origin`.
pub fn recover_resolver(
    store: &impl Store,
    head: &Head,
    origin: Origin,
    serial: NonZeroU128,
) -> Result<Option<PinToken>, StoreError> {
    let (mut group, issued) = open_enrolled(store, head, origin.lineage)?;
    let Some(pin) = read_record(&mut group, serial)?.filter(|pin| pin.origin == origin.compartment)
    else {
        return Ok(None);
    };
    check_issued(serial, issued)?;
    check_live_pin(&mut group, &pin)?;
    Ok(Some(PinToken {
        lineage: origin.lineage,
        serial,
        secret: pin.secret,
    }))
}

#[cfg(test)]
mod tests {
    use pigiron_promise_codec::{resolver_gate_key, ResolverGateId};
    use pigiron_promise_jobs::CompartmentId;

    use crate::{
        store::{memory::MemoryFault, MemoryStore, NextHead, Publication, Reconciliation},
        vm::{create_exponentiation_compartment, key_units},
    };

    use super::*;

    const LINEAGE: Lineage = Lineage::new([31; 32]);
    const ORIGIN: Origin = Origin::new(LINEAGE, 0);
    const NAME: &str = "resolveReply";

    fn next(revision: &str, consumer: Vec<u8>) -> NextHead {
        NextHead {
            revision: revision.to_owned(),
            format_version: crate::store::CONSUMER_MESSAGE_DELIVERY_FORMAT.to_owned(),
            consumer,
        }
    }

    fn provision(group: &mut impl StoreGroup) {
        initialize_consumer(group, LINEAGE).unwrap();
        create_exponentiation_compartment(group, ORIGIN.compartment, &[]).unwrap();

        let mut heap = Heap::for_initialization(group);
        let global = check_global(&mut heap, ORIGIN.compartment)
            .unwrap()
            .unwrap();
        let promise = heap.allocate_promise().unwrap();
        let pair = heap
            .allocate_resolver_pair(
                promise,
                ResolverGateId(1),
                CompartmentId(ORIGIN.compartment),
            )
            .unwrap();
        heap.set_property(global, &key_units(NAME), &Value::Object(pair.resolve))
            .unwrap();
    }

    #[test]
    fn a_receipt_is_bound_to_the_attempt_and_matching_live_issue() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        provision(&mut group);
        assert!(retain_resolver(
            &mut group,
            ORIGIN,
            &key_units("missing"),
            PinEntropy::new([0; 16]),
            "setup"
        )
        .unwrap()
        .is_none());
        assert_eq!(read_issued(&mut group).unwrap(), 0);
        assert!(matches!(
            group.commit(next("setup", vec![]), &[]),
            Publication::Committed(_)
        ));
        let setup = store.snapshot().unwrap().unwrap();
        let mut raw = store.begin(Some(&setup.revision)).unwrap();
        assert_eq!(
            retain_resolver(
                &mut raw,
                ORIGIN,
                &key_units(NAME),
                PinEntropy::new([0; 16]),
                "raw"
            )
            .err()
            .unwrap()
            .kind,
            StoreErrorKind::UnsupportedFormat,
        );
        raw.discard().unwrap();
        assert_eq!(
            open_consumer(&store, &setup, Lineage::new([0; 32]))
                .err()
                .unwrap()
                .kind,
            StoreErrorKind::Conflict,
        );

        let mut group = open_consumer(&store, &setup, LINEAGE).unwrap();
        let abandoned = retain_resolver(
            &mut group,
            ORIGIN,
            &key_units(NAME),
            PinEntropy::new([1; 16]),
            "issued",
        )
        .unwrap()
        .unwrap();
        assert!(abandoned.recover(&store, &setup, ORIGIN).unwrap().is_none());
        group.discard().unwrap();

        let mut group = open_consumer(&store, &setup, LINEAGE).unwrap();
        let issued = retain_resolver(
            &mut group,
            ORIGIN,
            &key_units(NAME),
            PinEntropy::new([2; 16]),
            "issued",
        )
        .unwrap()
        .unwrap();
        assert_eq!(issued.serial(), abandoned.serial());
        store.inject_fault(MemoryFault::LostAcknowledgement);
        let metadata = issued.serial().get().to_be_bytes().to_vec();
        assert!(matches!(
            group.commit(next("issued", metadata), &[]),
            Publication::Indeterminate(_)
        ));
        let reopened = store.clone();
        assert!(matches!(
            reopened.reconcile(Some("setup"), "issued", true),
            Reconciliation::Committed(_)
        ));
        let head = reopened.snapshot().unwrap().unwrap();
        assert!(abandoned
            .recover(&reopened, &head, ORIGIN)
            .unwrap()
            .is_none());
        assert!(issued
            .recover(&reopened, &head, Origin::new(LINEAGE, 1))
            .unwrap()
            .is_none());
        let token = issued.recover(&reopened, &head, ORIGIN).unwrap().unwrap();
        let serial = NonZeroU128::new(u128::from_be_bytes(
            head.consumer.clone().try_into().unwrap(),
        ))
        .unwrap();
        let recovered = recover_resolver(&reopened, &head, ORIGIN, serial)
            .unwrap()
            .unwrap();
        assert_eq!(token.to_bytes(), recovered.to_bytes());

        let mut group = open_consumer(&reopened, &head, LINEAGE).unwrap();
        assert!(!release_resolver(&mut group, Origin::new(LINEAGE, 1), &token).unwrap());
        assert!(release_resolver(&mut group, ORIGIN, &token).unwrap());
        assert!(!release_resolver(&mut group, ORIGIN, &token).unwrap());
        group.discard().unwrap();
        assert!(recover_resolver(&reopened, &head, ORIGIN, serial)
            .unwrap()
            .is_some());

        let mut group = open_consumer(&reopened, &head, LINEAGE).unwrap();
        assert!(release_resolver(&mut group, ORIGIN, &token).unwrap());
        assert!(matches!(
            group.commit(next("released", vec![]), &[]),
            Publication::Committed(_)
        ));
        let released = reopened.snapshot().unwrap().unwrap();
        assert!(recover_resolver(&reopened, &released, ORIGIN, serial)
            .unwrap()
            .is_none());
        let mut group = open_consumer(&reopened, &released, LINEAGE).unwrap();
        let later = retain_resolver(
            &mut group,
            ORIGIN,
            &key_units(NAME),
            PinEntropy::new([3; 16]),
            "later",
        )
        .unwrap()
        .unwrap();
        assert_eq!(later.serial().get(), serial.get() + 1);
    }

    #[test]
    fn a_selected_pin_above_the_committed_issuance_mark_fails_the_group() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        provision(&mut group);
        let receipt = retain_resolver(
            &mut group,
            ORIGIN,
            &key_units(NAME),
            PinEntropy::new([1; 16]),
            "issued",
        )
        .unwrap()
        .unwrap();
        let Publication::Committed(_) = group.commit(next("issued", vec![]), &[]) else {
            panic!("pin issuance failed");
        };
        let head = store.snapshot().unwrap().unwrap();
        let token = receipt.recover(&store, &head, ORIGIN).unwrap().unwrap();
        let mut group = open_consumer(&store, &head, LINEAGE).unwrap();
        group
            .stage_group(&[Change::Put(root(ISSUED_KEY), encode_issued(0).to_vec())])
            .unwrap();
        let Publication::Committed(_) = group.commit(next("broken", vec![]), &[]) else {
            panic!("failed to install malformed fixture");
        };
        let head = store.snapshot().unwrap().unwrap();

        let mut group = open_consumer(&store, &head, LINEAGE).unwrap();
        let error = super::super::run_resolver_delivery(
            &mut group,
            ORIGIN,
            &token,
            super::super::Scalar::Undefined,
            10,
        )
        .unwrap_err();
        assert_eq!(error.kind, StoreErrorKind::Corrupt);
        let mut group = open_consumer(&store, &head, LINEAGE).unwrap();
        let unissued = PinToken {
            serial: NonZeroU128::MAX,
            ..token
        };
        assert!(!release_resolver(&mut group, ORIGIN, &unissued).unwrap());
        let error = release_resolver(&mut group, ORIGIN, &token).unwrap_err();
        assert_eq!(error.kind, StoreErrorKind::Corrupt);
        assert!(open_consumer(&store, &head, LINEAGE).is_ok());
    }

    #[test]
    fn a_malformed_selected_gate_fails_the_group() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        provision(&mut group);
        let gate = PointKey {
            space: Space::Execution,
            key: resolver_gate_key(ResolverGateId(1)).to_vec(),
        };
        group.stage_group(&[Change::Put(gate, vec![255])]).unwrap();
        let result = retain_resolver(
            &mut group,
            ORIGIN,
            &key_units(NAME),
            PinEntropy::new([1; 16]),
            "attempt",
        );
        assert_eq!(result.err().unwrap().kind, StoreErrorKind::Corrupt);
        assert!(store.begin(None).is_ok());
    }

    #[test]
    fn a_conflicting_function_companion_fails_the_group() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        provision(&mut group);
        let mut heap = Heap::new(&mut group);
        let global = check_global(&mut heap, ORIGIN.compartment)
            .unwrap()
            .unwrap();
        let Value::Object(target) = heap.get_property(global, &key_units(NAME)).unwrap() else {
            panic!("the provisioned resolver is missing");
        };
        let key = crate::heap::method_home::method_home_key(target);
        group
            .stage_group(&[Change::Put(key, global.to_bytes().to_vec())])
            .unwrap();
        let result = retain_resolver(
            &mut group,
            ORIGIN,
            &key_units(NAME),
            PinEntropy::new([1; 16]),
            "attempt",
        );
        assert_eq!(result.err().unwrap().kind, StoreErrorKind::Corrupt);
        assert!(store.begin(None).is_ok());
    }

    #[test]
    fn exhausted_issuance_leaves_the_group_unchanged() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        provision(&mut group);
        group
            .stage_group(&[Change::Put(
                root(ISSUED_KEY),
                encode_issued(u128::MAX).to_vec(),
            )])
            .unwrap();
        let result = retain_resolver(
            &mut group,
            ORIGIN,
            &key_units(NAME),
            PinEntropy::new([1; 16]),
            "attempt",
        );
        assert_eq!(result.err().unwrap().kind, StoreErrorKind::Conflict);
        assert_eq!(read_issued(&mut group).unwrap(), u128::MAX);
        assert!(read_record(&mut group, NonZeroU128::MIN).unwrap().is_none());
    }
}
