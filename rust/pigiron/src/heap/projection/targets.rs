//! Pure checks of individual projection target obligations.

use crate::{
    compiler::ScriptProfile,
    heap::{
        bigint_wrapper::{validate_slot, wrapper_key, MAX_SLOT_BYTES, WRAPPER_TAG},
        inventory::{AsyncFrameSlotKind, PointEdge},
        object_key,
        symbol::{symbol_metadata_key, SymbolMeta},
        u64_record, ObjectKind, OBJECT_ALLOCATION_KEY,
    },
    store::{PointKey, Space, StoreError},
};

use super::{
    corrupt, decode_projection_header_for_profile, projection_profile, ProjectionDescriptorKind,
    ProjectionEdge, ProjectionFact, ProjectionPropertyKey, OBJECT_PREFIX, PROFILE,
};

/// Maximum object header length in the supported projection profiles.
pub const MAX_TARGET_HEADER_BYTES: usize = 1 + 3 * 8;

/// Maximum number of checks contributed by a single local fact.
pub const MAX_PROJECTION_OBLIGATIONS: usize = 1 + super::MAX_PROJECTION_EDGES;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectionObligationRole {
    RootValue,
    PrototypeOwner,
    PrototypeValue,
    DescriptorOwner,
    DescriptorValue,
    Getter,
    Setter,
    DescriptorSymbolKey,
    AsyncScope,
    AsyncValue,
    /// Owned scalar selected by a wrapper header.
    BigIntData,
    /// Reverse validation of a scalar's owner. This is not a guest reference.
    BigIntWrapperOwner,
    /// Allocation frontier check for the wrapper identity.
    BigIntWrapperAllocation,
    /// Allocation frontier check for an object reference or selected ordinary header.
    ObjectAllocation,
}

impl ProjectionObligationRole {
    fn requires_callable(self) -> bool {
        matches!(self, Self::Getter | Self::Setter)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectionObligation {
    pub role: ProjectionObligationRole,
    pub target: ProjectionEdge,
}

impl ProjectionObligation {
    /// Exact heap header address, if this obligation references a heap object.
    pub fn header_key(&self) -> Option<PointKey> {
        match self.target {
            ProjectionEdge::Object(id)
                if !matches!(
                    self.role,
                    ProjectionObligationRole::BigIntData
                        | ProjectionObligationRole::BigIntWrapperAllocation
                        | ProjectionObligationRole::ObjectAllocation
                ) =>
            {
                Some(object_key(id, OBJECT_PREFIX))
            }
            _ => None,
        }
    }

    /// Exact immutable BigInt scalar address, with its maximum encoded width.
    pub fn bigint_data_key(&self) -> Option<(PointKey, usize)> {
        match (self.role, &self.target) {
            (ProjectionObligationRole::BigIntData, ProjectionEdge::Object(id)) => {
                Some((wrapper_key(*id), MAX_SLOT_BYTES))
            }
            _ => None,
        }
    }

    /// Exact object allocation frontier address for a BigInt wrapper obligation.
    pub fn bigint_allocation_key(&self) -> Option<PointKey> {
        (self.role == ProjectionObligationRole::BigIntWrapperAllocation).then(|| PointKey {
            space: Space::Allocation,
            key: OBJECT_ALLOCATION_KEY.to_vec(),
        })
    }

    /// Exact object allocation frontier address for any allocation obligation.
    pub fn allocation_key(&self) -> Option<PointKey> {
        if self.role == ProjectionObligationRole::ObjectAllocation {
            return Some(PointKey {
                space: Space::Allocation,
                key: OBJECT_ALLOCATION_KEY.to_vec(),
            });
        }
        self.bigint_allocation_key()
    }

    /// Exact Symbol metadata address, if this obligation references a guest symbol.
    pub fn guest_symbol_metadata_key(&self) -> Option<PointKey> {
        match self.target {
            ProjectionEdge::DynamicSymbol(id) => Some(symbol_metadata_key(id)),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectionObligationStatus {
    /// A valid header for the selected profile, including function kind where required.
    HeaderPresent,
    IntrinsicValid,
    MissingHeader,
    NotCallable,
    NotOrdinary,
    PendingEndowment,
    /// Symbol metadata framing is valid. Text, registry and provenance remain unverified.
    GuestSymbolMetadataPresent,
    /// No Symbol metadata was found at the exact guest symbol identity.
    MissingGuestSymbolMetadata,
    BigIntDataPresent,
    MissingBigIntData,
    BigIntWrapperOwnerPresent,
    MissingBigIntWrapperOwner,
    BigIntWrapperIssued,
    ObjectIssued,
}

/// Derive obligations in owner-first and then reference order from a local fact.
/// Only the fixed-width identities and role flags are read.
pub fn projection_obligations(
    fact: &ProjectionFact,
) -> Result<Vec<ProjectionObligation>, StoreError> {
    use ProjectionObligationRole::*;

    let mut obligations = Vec::new();
    let mut push = |role, target| obligations.push(ProjectionObligation { role, target });
    match fact {
        ProjectionFact::NamedRoot { edges, .. } => match edges.as_slice() {
            [] => {}
            [edge] => push(RootValue, edge.clone()),
            _ => return Err(corrupt("invalid projected root reference count")),
        },
        ProjectionFact::Prototype { owner, edges } => {
            push(PrototypeOwner, ProjectionEdge::Object(*owner));
            match edges.as_slice() {
                [] => {}
                [edge] => push(PrototypeValue, edge.clone()),
                _ => return Err(corrupt("invalid projected prototype reference count")),
            }
        }
        ProjectionFact::Property {
            owner,
            key,
            kind,
            edges,
        } => {
            push(DescriptorOwner, ProjectionEdge::Object(*owner));
            let (value_edges, symbol) = match key {
                ProjectionPropertyKey::String(_) => (edges.as_slice(), None),
                ProjectionPropertyKey::Symbol(symbol) => match edges.split_last() {
                    Some((ProjectionEdge::WellKnownSymbol(edge), rest)) if edge == symbol => {
                        (rest, Some(ProjectionEdge::WellKnownSymbol(*symbol)))
                    }
                    _ => return Err(corrupt("invalid projected descriptor symbol edge")),
                },
                ProjectionPropertyKey::DynamicSymbol(symbol) => match edges.split_last() {
                    Some((ProjectionEdge::DynamicSymbol(edge), rest)) if edge == symbol => {
                        (rest, Some(ProjectionEdge::DynamicSymbol(*symbol)))
                    }
                    _ => return Err(corrupt("invalid projected descriptor dynamic symbol edge")),
                },
            };
            match (kind, value_edges) {
                (ProjectionDescriptorKind::Data, []) => {}
                (ProjectionDescriptorKind::Data, [edge]) => push(DescriptorValue, edge.clone()),
                (ProjectionDescriptorKind::Accessor { getter, setter }, edges)
                    if edges.len() == usize::from(*getter) + usize::from(*setter) =>
                {
                    let mut edges = edges.iter();
                    for (present, role) in [(*getter, Getter), (*setter, Setter)] {
                        if present {
                            push(
                                role,
                                edges.next().expect("validated accessor count").clone(),
                            );
                        }
                    }
                }
                _ => return Err(corrupt("invalid projected descriptor reference count")),
            }
            if let Some(symbol) = symbol {
                push(DescriptorSymbolKey, symbol);
            }
        }
        ProjectionFact::AsyncFrameSlot { candidate, .. } => {
            match (&candidate.kind, &candidate.edge) {
                (_, None) => {}
                (AsyncFrameSlotKind::Scope, Some(PointEdge::Object(id))) => {
                    push(AsyncScope, ProjectionEdge::Object(*id));
                }
                (AsyncFrameSlotKind::Value(_), Some(edge)) => {
                    let target = match edge {
                        PointEdge::Object(id) => ProjectionEdge::Object(*id),
                        PointEdge::Endowment { identity, tag } => ProjectionEdge::Endowment {
                            identity: *identity,
                            tag: *tag,
                        },
                        PointEdge::Intrinsic(native) => ProjectionEdge::Intrinsic(*native),
                        PointEdge::WellKnownSymbol(symbol) => {
                            ProjectionEdge::WellKnownSymbol(*symbol)
                        }
                        PointEdge::DynamicSymbol(symbol) => ProjectionEdge::DynamicSymbol(*symbol),
                        _ => return Err(corrupt("invalid projected async value edge")),
                    };
                    push(AsyncValue, target);
                }
                _ => return Err(corrupt("invalid projected async scope edge")),
            }
        }
        ProjectionFact::BigIntWrapper { owner } => {
            push(BigIntData, ProjectionEdge::Object(*owner));
            push(BigIntWrapperAllocation, ProjectionEdge::Object(*owner));
        }
        ProjectionFact::BigIntData { owner } => {
            push(BigIntWrapperOwner, ProjectionEdge::Object(*owner));
            push(BigIntWrapperAllocation, ProjectionEdge::Object(*owner));
        }
        ProjectionFact::OrdinaryObject { .. } | ProjectionFact::CoverageBlocker => {}
    }
    Ok(obligations)
}

/// Derive source obligations including the allocation checks for selected
/// profile 58 consumer object paths.
pub fn projection_obligations_for_format(
    format: &str,
    fact: &ProjectionFact,
) -> Result<Vec<ProjectionObligation>, StoreError> {
    let profile = projection_profile(format)?;
    let mut obligations = projection_obligations(fact)?;
    if profile != ScriptProfile::BigIntComparisons58 {
        return Ok(obligations);
    }

    use ProjectionObligationRole::ObjectAllocation;
    let mut add_frontier = |owner| {
        let item = ProjectionObligation {
            role: ObjectAllocation,
            target: ProjectionEdge::Object(owner),
        };
        if !obligations.contains(&item) {
            obligations.push(item);
        }
    };
    match fact {
        ProjectionFact::OrdinaryObject { owner } => add_frontier(*owner),
        ProjectionFact::NamedRoot { edges, .. } => match edges.as_slice() {
            [] => {}
            [ProjectionEdge::Object(target)] => add_frontier(*target),
            _ => return Err(corrupt("unsupported projected root target")),
        },
        ProjectionFact::Property {
            owner,
            key: ProjectionPropertyKey::String(_),
            kind: ProjectionDescriptorKind::Data,
            edges,
        } => {
            let [ProjectionEdge::Object(target)] = edges.as_slice() else {
                return Err(corrupt("unsupported projected data target"));
            };
            add_frontier(*owner);
            add_frontier(*target);
        }
        ProjectionFact::BigIntData { .. }
        | ProjectionFact::BigIntWrapper { .. }
        | ProjectionFact::CoverageBlocker => {}
        _ => return Err(corrupt("unsupported projected source family")),
    }
    Ok(obligations)
}

/// Check a single obligation. Supply the record at `header_key()` for a heap
/// target when present, and `None` for a missing heap header or a target with
/// no heap lookup. Role and target combinations must be admissible in format
/// 16. This check does not validate the target's companions.
pub fn check_projection_obligation(
    obligation: &ProjectionObligation,
    header: Option<&[u8]>,
) -> Result<ProjectionObligationStatus, StoreError> {
    check_projection_obligation_for_profile(PROFILE, obligation, header)
}

/// Check a single target in the same checkpoint format used to classify its source.
///
/// Supply the record at the obligation's derived lookup key, when present.
/// Use `None` for a missing record or an obligation without a lookup key.
/// For a BigInt wrapper, these are individual checks of the owned scalar,
/// reverse owner header, or allocation frontier. This operation performs no I/O.
pub fn check_projection_obligation_for_format(
    format: &str,
    obligation: &ProjectionObligation,
    record: Option<&[u8]>,
) -> Result<ProjectionObligationStatus, StoreError> {
    check_projection_obligation_for_profile(projection_profile(format)?, obligation, record)
}

/// Check a target using the supported source profile that decoded its reference.
pub(crate) fn check_projection_obligation_for_profile(
    profile: ScriptProfile,
    obligation: &ProjectionObligation,
    record: Option<&[u8]>,
) -> Result<ProjectionObligationStatus, StoreError> {
    use ProjectionObligationRole::*;
    use ProjectionObligationStatus::*;

    if matches!(
        obligation.role,
        BigIntData | BigIntWrapperOwner | BigIntWrapperAllocation
    ) {
        let ProjectionEdge::Object(owner) = obligation.target else {
            return Err(corrupt("invalid projected wrapper identity"));
        };
        if !profile.has_bigint_objects() || owner.nonzero().is_none() {
            return Err(corrupt("inadmissible projected wrapper identity"));
        }
        return match (obligation.role, record) {
            (BigIntData, Some(bytes)) => {
                validate_slot(bytes)?;
                Ok(BigIntDataPresent)
            }
            (BigIntData, None) => Ok(MissingBigIntData),
            (BigIntWrapperOwner, Some([WRAPPER_TAG])) => Ok(BigIntWrapperOwnerPresent),
            (BigIntWrapperOwner, Some(_)) => Err(corrupt("invalid projected BigIntData owner")),
            (BigIntWrapperOwner, None) => Ok(MissingBigIntWrapperOwner),
            (BigIntWrapperAllocation, Some(bytes))
                if u64::from_be_bytes(owner.to_bytes()) <= u64_record(bytes)? =>
            {
                Ok(BigIntWrapperIssued)
            }
            _ => Err(corrupt(
                "invalid projected BigInt wrapper allocation frontier",
            )),
        };
    }

    if profile == ScriptProfile::BigIntComparisons58 {
        let ProjectionEdge::Object(owner) = obligation.target else {
            return Err(corrupt("invalid projected object identity"));
        };
        if obligation.role == ObjectAllocation {
            if owner.nonzero().is_none()
                || !matches!(record, Some(bytes) if u64::from_be_bytes(owner.to_bytes()) <= u64_record(bytes)?)
            {
                return Err(corrupt("invalid projected object allocation frontier"));
            }
            return Ok(ObjectIssued);
        }
        if !matches!(
            obligation.role,
            RootValue | DescriptorOwner | DescriptorValue
        ) {
            return Err(crate::store::incompatible_format());
        }
    } else if profile.has_bigint_objects() {
        return Err(crate::store::incompatible_format());
    }

    let admissible = match obligation.role {
        RootValue | DescriptorValue | AsyncValue => true,
        BigIntData | BigIntWrapperOwner | BigIntWrapperAllocation | ObjectAllocation => false,
        PrototypeOwner | DescriptorOwner | AsyncScope => {
            matches!(obligation.target, ProjectionEdge::Object(_))
        }
        PrototypeValue | Getter | Setter => matches!(
            obligation.target,
            ProjectionEdge::Object(_)
                | ProjectionEdge::Intrinsic(_)
                | ProjectionEdge::Endowment { .. }
        ),
        DescriptorSymbolKey => matches!(
            obligation.target,
            ProjectionEdge::WellKnownSymbol(_) | ProjectionEdge::DynamicSymbol(_)
        ),
    };
    if !admissible {
        return Err(corrupt("invalid projected target for obligation role"));
    }
    let requires_callable = obligation.role.requires_callable();
    let status = match obligation.target {
        ProjectionEdge::Object(id) => {
            if id.nonzero().is_none() {
                return Err(corrupt("zero projected object identity"));
            }
            let Some(bytes) = record else {
                return Ok(MissingHeader);
            };
            let object = decode_projection_header_for_profile(bytes, profile)?;
            if obligation.role == AsyncScope && object.kind() != ObjectKind::Ordinary {
                NotOrdinary
            } else if requires_callable && object.kind() != ObjectKind::Function {
                NotCallable
            } else {
                HeaderPresent
            }
        }
        ProjectionEdge::DynamicSymbol(_) if profile.has_guest_symbols() => {
            let Some(bytes) = record else {
                return Ok(MissingGuestSymbolMetadata);
            };
            SymbolMeta::decode(bytes)?;
            GuestSymbolMetadataPresent
        }
        _ if record.is_some() => return Err(corrupt("unexpected projected target record")),
        ProjectionEdge::Endowment { identity, .. } => {
            if identity.nonzero().is_none() {
                return Err(corrupt("zero projected endowment identity"));
            }
            PendingEndowment
        }
        ProjectionEdge::Intrinsic(native) => {
            let identity = native
                .intrinsic_identity()
                .ok_or_else(|| corrupt("projected native reference has no intrinsic identity"))?;
            if profile.manifest().intrinsic(identity.name()).is_none() {
                return Err(corrupt(
                    "projected intrinsic identity outside source profile",
                ));
            }
            if requires_callable && !native.is_callable(profile) {
                return Err(corrupt("projected intrinsic accessor is not callable"));
            }
            IntrinsicValid
        }
        ProjectionEdge::WellKnownSymbol(symbol) => {
            if profile.manifest().symbol(symbol.name()).is_none() {
                return Err(corrupt("projected symbol identity outside source profile"));
            }
            IntrinsicValid
        }
        ProjectionEdge::DynamicSymbol(_) => {
            return Err(corrupt("projected dynamic symbol outside source profile"));
        }
    };
    Ok(status)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        heap::{method_home::METHOD_FUNCTION_TAG, DynamicSymbolId, Native, Object, ObjectId},
        store::StoreErrorKind,
    };

    fn id(number: u64) -> ObjectId {
        ObjectId::read(&number.to_be_bytes()).unwrap()
    }

    fn check(
        role: ProjectionObligationRole,
        target: ProjectionEdge,
        header: Option<&[u8]>,
    ) -> Result<ProjectionObligationStatus, StoreError> {
        check_projection_obligation(&ProjectionObligation { role, target }, header)
    }

    #[test]
    fn accessor_and_symbol_key_roles_keep_their_positions() {
        use ProjectionObligationRole::*;

        let symbol = PROFILE.manifest().symbol("species").unwrap();
        let fact = ProjectionFact::Property {
            owner: id(1),
            key: ProjectionPropertyKey::Symbol(symbol),
            kind: ProjectionDescriptorKind::Accessor {
                getter: false,
                setter: true,
            },
            edges: vec![
                ProjectionEdge::Object(id(2)),
                ProjectionEdge::WellKnownSymbol(symbol),
            ],
        };
        let obligations = projection_obligations(&fact).unwrap();
        assert_eq!(
            obligations,
            [
                ProjectionObligation {
                    role: DescriptorOwner,
                    target: ProjectionEdge::Object(id(1))
                },
                ProjectionObligation {
                    role: Setter,
                    target: ProjectionEdge::Object(id(2))
                },
                ProjectionObligation {
                    role: DescriptorSymbolKey,
                    target: ProjectionEdge::WellKnownSymbol(symbol)
                },
            ],
        );
        assert_eq!(
            obligations[1].header_key(),
            Some(object_key(id(2), OBJECT_PREFIX))
        );
        assert_eq!(obligations[2].header_key(), None);
    }

    #[test]
    fn heap_checks_separate_absent_malformed_and_wrong_kind_headers() {
        use ProjectionObligationRole::*;
        use ProjectionObligationStatus::*;

        let target = ProjectionEdge::Object(id(2));
        assert_eq!(
            check(RootValue, target.clone(), None).unwrap(),
            MissingHeader
        );
        for role in [
            PrototypeOwner,
            PrototypeValue,
            DescriptorOwner,
            DescriptorValue,
            RootValue,
        ] {
            assert_eq!(
                check(role, target.clone(), Some(&Object::Array(0).encode())).unwrap(),
                HeaderPresent,
            );
        }
        for header in [&[][..], &[0xff], &[2], &[0; MAX_TARGET_HEADER_BYTES + 1]] {
            assert_eq!(
                check(Getter, target.clone(), Some(header))
                    .unwrap_err()
                    .kind,
                StoreErrorKind::Corrupt
            );
        }
        assert_eq!(
            check(Getter, target.clone(), Some(&[1])).unwrap(),
            NotCallable
        );
        for header in [
            Object::Function,
            Object::ConstructibleClosure,
            Object::BoundFunction {
                constructible: false,
            },
            Object::PromiseFinallyFunction,
        ] {
            assert_eq!(
                check(Setter, target.clone(), Some(&header.encode())).unwrap(),
                HeaderPresent
            );
        }
        assert_eq!(
            check(Getter, target.clone(), Some(&[METHOD_FUNCTION_TAG])).unwrap(),
            HeaderPresent
        );
        let map = Object::IndexedMap(Default::default()).encode();
        assert_eq!(map.len(), MAX_TARGET_HEADER_BYTES);
        assert_eq!(
            check(DescriptorOwner, target, Some(&map)).unwrap(),
            HeaderPresent
        );
    }

    #[test]
    fn fabricated_role_target_combinations_fail_before_header_checks() {
        use ProjectionObligationRole::*;

        let object = ProjectionEdge::Object(id(1));
        let symbol = ProjectionEdge::WellKnownSymbol(PROFILE.manifest().symbol("species").unwrap());
        let endowment = ProjectionEdge::Endowment {
            identity: id(2),
            tag: 12,
        };
        let intrinsic = ProjectionEdge::Intrinsic(Native::PromisePrototype);
        let invalid = [
            (DescriptorSymbolKey, object.clone()),
            (DescriptorSymbolKey, endowment.clone()),
            (DescriptorSymbolKey, intrinsic.clone()),
            (DescriptorOwner, symbol.clone()),
            (PrototypeOwner, endowment),
            (AsyncScope, intrinsic.clone()),
            (PrototypeValue, symbol.clone()),
            (Getter, symbol.clone()),
            (Setter, symbol),
            (Getter, intrinsic),
        ];
        for (role, target) in invalid {
            assert_eq!(
                check(role, target, None).unwrap_err().kind,
                StoreErrorKind::Corrupt
            );
        }
        assert_eq!(
            check(DescriptorSymbolKey, object, Some(&[1]))
                .unwrap_err()
                .kind,
            StoreErrorKind::Corrupt,
        );
    }

    #[test]
    fn scope_requires_ordinary_header_while_value_accepts_array() {
        use ProjectionObligationRole::*;
        use ProjectionObligationStatus::*;

        let target = ProjectionEdge::Object(id(2));
        let array = Object::Array(0).encode();
        assert_eq!(
            check(AsyncScope, target.clone(), Some(&array)).unwrap(),
            NotOrdinary
        );
        assert_eq!(
            check(AsyncValue, target.clone(), Some(&array)).unwrap(),
            HeaderPresent
        );
        assert_eq!(
            check(AsyncScope, target, Some(&[1])).unwrap(),
            HeaderPresent
        );
    }

    #[test]
    fn named_intrinsics_and_pending_endowments_require_no_heap_header() {
        use ProjectionObligationRole::*;
        use ProjectionObligationStatus::*;

        let symbol = PROFILE.manifest().symbol("species").unwrap();
        assert_eq!(
            check(
                DescriptorSymbolKey,
                ProjectionEdge::WellKnownSymbol(symbol),
                None
            )
            .unwrap(),
            IntrinsicValid,
        );
        assert_eq!(
            check(Getter, ProjectionEdge::Intrinsic(Native::MapGet), None).unwrap(),
            IntrinsicValid,
        );
        assert_eq!(
            check(
                Getter,
                ProjectionEdge::Endowment {
                    identity: id(3),
                    tag: 42
                },
                None,
            )
            .unwrap(),
            PendingEndowment,
        );
    }

    #[test]
    fn current_profile_checks_header_and_intrinsic_roles_with_current_codecs() {
        use ProjectionObligationRole::*;
        use ProjectionObligationStatus::*;

        let profile = ScriptProfile::StringFromCodePoint55;
        let native = Native::from_manifest_id(
            profile
                .manifest()
                .intrinsic("String.fromCodePoint")
                .unwrap(),
        );
        let accessor = ProjectionObligation {
            role: Getter,
            target: ProjectionEdge::Intrinsic(native),
        };
        assert_eq!(
            check_projection_obligation_for_profile(profile, &accessor, None).unwrap(),
            IntrinsicValid,
        );
        assert!(check_projection_obligation(&accessor, None).is_err());

        let non_callable = ProjectionObligation {
            target: ProjectionEdge::Intrinsic(Native::PromisePrototype),
            ..accessor
        };
        assert!(check_projection_obligation_for_profile(profile, &non_callable, None).is_err());

        let owner = ProjectionObligation {
            role: DescriptorOwner,
            target: ProjectionEdge::Object(id(1)),
        };
        let header = Object::SymbolWrapper.encode();
        assert_eq!(
            check_projection_obligation_for_profile(profile, &owner, Some(&header)).unwrap(),
            HeaderPresent,
        );
        assert!(check_projection_obligation(&owner, Some(&header)).is_err());
    }

    #[test]
    fn dynamic_symbol_roles_require_distinct_native_metadata_probes() {
        use ProjectionObligationRole::*;
        use ProjectionObligationStatus::*;

        let value = DynamicSymbolId::new(1).unwrap();
        let key = DynamicSymbolId::new(2).unwrap();
        let fact = ProjectionFact::Property {
            owner: id(1),
            key: ProjectionPropertyKey::DynamicSymbol(key),
            kind: ProjectionDescriptorKind::Data,
            edges: vec![
                ProjectionEdge::DynamicSymbol(value),
                ProjectionEdge::DynamicSymbol(key),
            ],
        };
        let obligations = projection_obligations(&fact).unwrap();
        for (obligation, role, identity) in [
            (&obligations[1], DescriptorValue, value),
            (&obligations[2], DescriptorSymbolKey, key),
        ] {
            assert_eq!(obligation.role, role);
            assert_eq!(obligation.target, ProjectionEdge::DynamicSymbol(identity));
            assert_eq!(obligation.header_key(), None);
            assert_eq!(
                obligation.guest_symbol_metadata_key(),
                Some(symbol_metadata_key(identity)),
            );
            let check = |record| {
                check_projection_obligation_for_profile(
                    ScriptProfile::StringFromCodePoint55,
                    obligation,
                    record,
                )
            };
            assert_eq!(check(None).unwrap(), MissingGuestSymbolMetadata,);
            assert_eq!(
                check(Some(&[2, 0, 0, 0, 1])).unwrap(),
                GuestSymbolMetadataPresent,
            );
            assert_eq!(
                check(Some(&[0, 0, 0, 0, 1])).unwrap_err().kind,
                StoreErrorKind::Corrupt,
            );
            assert!(check_projection_obligation(obligation, None).is_err());
        }
        let ProjectionFact::Property {
            owner, key, kind, ..
        } = fact
        else {
            unreachable!();
        };
        let wrong_key = ProjectionFact::Property {
            owner,
            key,
            kind,
            edges: vec![ProjectionEdge::DynamicSymbol(value)],
        };
        assert!(projection_obligations(&wrong_key).is_err());
    }

    #[test]
    fn format_aware_pure_checker_admits_guest_symbols_in_registered_current_profiles() {
        use ProjectionObligationRole::RootValue;
        use ProjectionObligationStatus::GuestSymbolMetadataPresent;

        let symbol = ProjectionObligation {
            role: RootValue,
            target: ProjectionEdge::DynamicSymbol(DynamicSymbolId::new(1).unwrap()),
        };
        let metadata = Some(&[0, 0, 0, 0, 0][..]);
        for format in ["55", "55+consumer-invoke-1", "56", "56+consumer-invoke-1"] {
            assert_eq!(
                check_projection_obligation_for_format(format, &symbol, metadata).unwrap(),
                GuestSymbolMetadataPresent,
            );
        }
        for (format, kind) in [
            ("16", StoreErrorKind::Corrupt),
            ("54", StoreErrorKind::UnsupportedFormat),
            ("57", StoreErrorKind::UnsupportedFormat),
        ] {
            assert_eq!(
                check_projection_obligation_for_format(format, &symbol, metadata)
                    .unwrap_err()
                    .kind,
                kind,
            );
        }
    }
}
