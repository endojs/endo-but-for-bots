//! Pure checks of individual format 16 projection target obligations.

use crate::{
    heap::{
        inventory::{AsyncFrameSlotKind, PointEdge},
        object_key, ObjectKind,
    },
    store::{PointKey, StoreError},
};

use super::{
    corrupt, decode_projection_header, ProjectionDescriptorKind, ProjectionEdge, ProjectionFact,
    ProjectionPropertyKey, OBJECT_PREFIX, PROFILE,
};

/// Maximum length of a format 16 object header, attained by an indexed Map.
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
    /// Exact heap header address, if this obligation calls for a point probe.
    pub fn header_key(&self) -> Option<PointKey> {
        match self.target {
            ProjectionEdge::Object(id) => Some(object_key(id, OBJECT_PREFIX)),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProjectionObligationStatus {
    /// A valid format 16 header, including function kind where required.
    HeaderPresent,
    IntrinsicValid,
    MissingHeader,
    NotCallable,
    NotOrdinary,
    PendingEndowment,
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
                        (rest, Some(*symbol))
                    }
                    _ => return Err(corrupt("invalid projected descriptor symbol edge")),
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
                push(DescriptorSymbolKey, ProjectionEdge::WellKnownSymbol(symbol));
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
                        _ => return Err(corrupt("invalid projected async value edge")),
                    };
                    push(AsyncValue, target);
                }
                _ => return Err(corrupt("invalid projected async scope edge")),
            }
        }
        ProjectionFact::OrdinaryObject { .. } | ProjectionFact::CoverageBlocker => {}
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
    use ProjectionObligationRole::*;
    use ProjectionObligationStatus::*;

    let admissible = match obligation.role {
        RootValue | DescriptorValue | AsyncValue => true,
        PrototypeOwner | DescriptorOwner | AsyncScope => {
            matches!(obligation.target, ProjectionEdge::Object(_))
        }
        PrototypeValue | Getter | Setter => matches!(
            obligation.target,
            ProjectionEdge::Object(_)
                | ProjectionEdge::Intrinsic(_)
                | ProjectionEdge::Endowment { .. }
        ),
        DescriptorSymbolKey => matches!(obligation.target, ProjectionEdge::WellKnownSymbol(_)),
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
            let Some(bytes) = header else {
                return Ok(MissingHeader);
            };
            let object = decode_projection_header(bytes)?;
            if obligation.role == AsyncScope && object.kind() != ObjectKind::Ordinary {
                NotOrdinary
            } else if requires_callable && object.kind() != ObjectKind::Function {
                NotCallable
            } else {
                HeaderPresent
            }
        }
        _ if header.is_some() => return Err(corrupt("unexpected projected object header")),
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
            if PROFILE.manifest().intrinsic(identity.name()).is_none() {
                return Err(corrupt("projected intrinsic identity outside format 16"));
            }
            if requires_callable && !native.is_callable(PROFILE) {
                return Err(corrupt("projected intrinsic accessor is not callable"));
            }
            IntrinsicValid
        }
        ProjectionEdge::WellKnownSymbol(symbol) => {
            if PROFILE.manifest().symbol(symbol.name()).is_none() {
                return Err(corrupt("projected symbol identity outside format 16"));
            }
            IntrinsicValid
        }
    };
    Ok(status)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        heap::{method_home::METHOD_FUNCTION_TAG, Native, Object, ObjectId},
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
}
