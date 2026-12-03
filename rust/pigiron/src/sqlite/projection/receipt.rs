//! Compact private scratch encoding for per-point verification evidence.

use crate::{
    heap::projection::{
        targets::{
            check_projection_obligation, projection_obligations, ProjectionObligation,
            ProjectionObligationRole as Role, ProjectionObligationStatus as Status,
            MAX_PROJECTION_OBLIGATIONS,
        },
        ProjectionEdge, ProjectionFact,
    },
    store::{problem, StoreError, StoreErrorKind},
};

use super::{verify::projection_coverage_gaps, ProjectionCoverageGap as Gap};

const VERSION: u8 = 1;
const PREFIX_BYTES: usize = 3;
const OUTCOME_BYTES: usize = 2;

pub(super) const MAX_PROJECTION_RECEIPT_BYTES: usize =
    PREFIX_BYTES + OUTCOME_BYTES * MAX_PROJECTION_OBLIGATIONS;

// Scratch ABI: these tables are indexed by the encoded byte minus one.
const ROLES: &[Role] = &[
    Role::RootValue,
    Role::PrototypeOwner,
    Role::PrototypeValue,
    Role::DescriptorOwner,
    Role::DescriptorValue,
    Role::Getter,
    Role::Setter,
    Role::DescriptorSymbolKey,
    Role::AsyncScope,
    Role::AsyncValue,
];
const STATUSES: &[Status] = &[
    Status::HeaderPresent,
    Status::IntrinsicValid,
    Status::MissingHeader,
    Status::NotCallable,
    Status::NotOrdinary,
    Status::PendingEndowment,
];
const GAPS: &[Gap] = &[
    Gap::SourceFamily,
    Gap::OwnKeyIndex,
    Gap::PrototypeChain,
    Gap::AsyncFrameSlot,
];

/// Durable results for the roles of one stored local fact, in obligation order.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectionReceipt {
    pub outcomes: Vec<(Role, Status)>,
    pub coverage_gaps: Vec<Gap>,
}

fn corrupt(diagnostic: &'static str) -> StoreError {
    problem(StoreErrorKind::Corrupt, diagnostic)
}

pub(super) fn receipt_bytes(count: usize) -> Result<usize, StoreError> {
    if count > MAX_PROJECTION_OBLIGATIONS {
        return Err(corrupt("too many projection receipt outcomes"));
    }
    Ok(PREFIX_BYTES + OUTCOME_BYTES * count)
}

pub(super) fn encode_receipt(
    fact: &ProjectionFact,
    outcomes: &[(ProjectionObligation, Status)],
    coverage_gaps: &[Gap],
) -> Result<Vec<u8>, StoreError> {
    let size = receipt_bytes(outcomes.len())?;
    let obligations = projection_obligations(fact)?;
    if obligations.len() != outcomes.len() || projection_coverage_gaps(fact) != coverage_gaps {
        return Err(corrupt("projection receipt does not match local fact"));
    }
    let gap_mask = match coverage_gaps {
        [] => 0,
        [gap] => 1 << (code(GAPS, gap)? - 1),
        _ => return Err(corrupt("too many projection receipt coverage gaps")),
    };
    let mut bytes = Vec::with_capacity(size);
    bytes.extend([VERSION, outcomes.len() as u8, gap_mask]);
    for (expected, (obligation, status)) in obligations.iter().zip(outcomes) {
        if expected != obligation {
            return Err(corrupt(
                "projection receipt obligation does not match local fact",
            ));
        }
        let checked_without_header = check_projection_obligation(obligation, None)?;
        let possible = match obligation.target {
            ProjectionEdge::Object(_) => {
                valid_status(obligation.role, *status)
                    && matches!(
                        status,
                        Status::HeaderPresent
                            | Status::MissingHeader
                            | Status::NotCallable
                            | Status::NotOrdinary
                    )
            }
            _ => checked_without_header == *status,
        };
        if !possible {
            return Err(corrupt("invalid projection receipt status for target"));
        }
        bytes.extend([code(ROLES, &obligation.role)?, code(STATUSES, status)?]);
    }
    Ok(bytes)
}

fn code<T: Eq>(table: &[T], value: &T) -> Result<u8, StoreError> {
    table
        .iter()
        .position(|entry| entry == value)
        .map(|index| (index + 1) as u8)
        .ok_or_else(|| corrupt("value outside projection receipt encoding"))
}

fn entry<T: Copy>(table: &[T], byte: u8) -> Result<T, StoreError> {
    byte.checked_sub(1)
        .and_then(|index| table.get(usize::from(index)))
        .copied()
        .ok_or_else(|| corrupt("invalid projection receipt code"))
}

pub(super) fn decode_receipt(bytes: &[u8]) -> Result<ProjectionReceipt, StoreError> {
    let [VERSION, count, gap_mask, pairs @ ..] = bytes else {
        return Err(corrupt("invalid projection receipt version or prefix"));
    };
    let count = usize::from(*count);
    if bytes.len() != receipt_bytes(count)? {
        return Err(corrupt("invalid projection receipt length"));
    }
    let gap = match *gap_mask {
        0 => None,
        mask if mask.is_power_of_two() => Some(entry(GAPS, mask.trailing_zeros() as u8 + 1)?),
        _ => return Err(corrupt("invalid projection receipt coverage mask")),
    };
    let mut outcomes = Vec::with_capacity(count);
    for pair in pairs.chunks_exact(OUTCOME_BYTES) {
        let role = entry(ROLES, pair[0])?;
        let status = entry(STATUSES, pair[1])?;
        if !valid_status(role, status) {
            return Err(corrupt("invalid projection receipt status for role"));
        }
        outcomes.push((role, status));
    }
    if !valid_roles(gap, &outcomes) {
        return Err(corrupt("invalid projection receipt role order"));
    }
    Ok(ProjectionReceipt {
        outcomes,
        coverage_gaps: gap.into_iter().collect(),
    })
}

fn valid_status(role: Role, status: Status) -> bool {
    use Role::*;
    use Status::*;

    match status {
        HeaderPresent | MissingHeader => role != DescriptorSymbolKey,
        IntrinsicValid => matches!(
            role,
            RootValue
                | PrototypeValue
                | DescriptorValue
                | Getter
                | Setter
                | DescriptorSymbolKey
                | AsyncValue
        ),
        NotCallable => matches!(role, Getter | Setter),
        NotOrdinary => role == AsyncScope,
        PendingEndowment => matches!(
            role,
            RootValue | PrototypeValue | DescriptorValue | Getter | Setter | AsyncValue
        ),
        GuestSymbolMetadataPresent
        | MissingGuestSymbolMetadata
        | BigIntDataPresent
        | MissingBigIntData
        | BigIntWrapperOwnerPresent
        | MissingBigIntWrapperOwner
        | BigIntWrapperIssued
        | ObjectIssued => false,
    }
}

fn valid_roles(gap: Option<Gap>, outcomes: &[(Role, Status)]) -> bool {
    use Role::*;

    match (gap, outcomes) {
        (Some(Gap::OwnKeyIndex), [(DescriptorOwner, _), rest @ ..]) => {
            let descriptors = match rest {
                [descriptors @ .., (DescriptorSymbolKey, _)] => descriptors,
                _ => rest,
            };
            matches!(
                descriptors,
                [] | [(DescriptorValue | Getter | Setter, _)] | [(Getter, _), (Setter, _)]
            )
        }
        (None, [] | [(RootValue | PrototypeOwner, _)]) => true,
        (Some(Gap::SourceFamily), []) => true,
        (Some(Gap::PrototypeChain), [(PrototypeOwner, _), (PrototypeValue, _)]) => true,
        (Some(Gap::AsyncFrameSlot), [] | [(AsyncScope | AsyncValue, _)]) => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::heap::{
        projection::{ProjectionDescriptorKind, ProjectionPropertyKey},
        DynamicSymbolId, Native, ObjectId,
    };
    use pigiron_intrinsic_manifest as manifest;

    #[test]
    fn exact_maximum_width_and_ordered_roles_round_trip() {
        let owner = ObjectId::from_bytes(1_u64.to_be_bytes());
        let getter = ObjectId::from_bytes(2_u64.to_be_bytes());
        let symbol = manifest::symbol("species").unwrap();
        let fact = ProjectionFact::Property {
            owner,
            key: ProjectionPropertyKey::Symbol(symbol),
            kind: ProjectionDescriptorKind::Accessor {
                getter: true,
                setter: true,
            },
            edges: vec![
                ProjectionEdge::Object(getter),
                ProjectionEdge::Intrinsic(Native::MapGet),
                ProjectionEdge::WellKnownSymbol(symbol),
            ],
        };
        let expected = [
            (Role::DescriptorOwner, Status::HeaderPresent),
            (Role::Getter, Status::NotCallable),
            (Role::Setter, Status::IntrinsicValid),
            (Role::DescriptorSymbolKey, Status::IntrinsicValid),
        ];
        let outcomes: Vec<_> = projection_obligations(&fact)
            .unwrap()
            .into_iter()
            .zip(expected.map(|(_, status)| status))
            .collect();
        let bytes = encode_receipt(&fact, &outcomes, &[Gap::OwnKeyIndex]).unwrap();
        assert_eq!(bytes, [1, 4, 2, 4, 1, 6, 4, 7, 2, 8, 2]);
        assert_eq!(bytes.len(), MAX_PROJECTION_RECEIPT_BYTES);
        assert_eq!(
            decode_receipt(&bytes).unwrap(),
            ProjectionReceipt {
                outcomes: expected.to_vec(),
                coverage_gaps: vec![Gap::OwnKeyIndex]
            },
        );

        assert!(encode_receipt(&fact, &outcomes, &[]).is_err());
        let mut wrong_order = outcomes.clone();
        wrong_order.swap(1, 2);
        assert!(encode_receipt(&fact, &wrong_order, &[Gap::OwnKeyIndex]).is_err());
        let mut wrong_target = outcomes.clone();
        wrong_target[1].0.target = ProjectionEdge::Object(owner);
        assert!(encode_receipt(&fact, &wrong_target, &[Gap::OwnKeyIndex]).is_err());
        let mut wrong_status = outcomes;
        wrong_status[1].1 = Status::IntrinsicValid;
        assert!(encode_receipt(&fact, &wrong_status, &[Gap::OwnKeyIndex]).is_err());
    }

    #[test]
    fn zero_outcomes_preserve_coverage_distinctions() {
        let literal_root = ProjectionFact::NamedRoot {
            name: "literal".into(),
            edges: vec![],
        };
        assert_eq!(encode_receipt(&literal_root, &[], &[]).unwrap(), [1, 0, 0]);
        assert_eq!(
            encode_receipt(&ProjectionFact::CoverageBlocker, &[], &[Gap::SourceFamily]).unwrap(),
            [1, 0, 1],
        );
        for (mask, gap) in [
            (0, None),
            (1, Some(Gap::SourceFamily)),
            (8, Some(Gap::AsyncFrameSlot)),
        ] {
            let receipt = decode_receipt(&[1, 0, mask]).unwrap();
            assert!(receipt.outcomes.is_empty());
            assert_eq!(receipt.coverage_gaps, gap.into_iter().collect::<Vec<_>>());
        }
    }

    #[test]
    fn rejects_receipt_for_inadmissible_target_in_matching_fact() {
        let owner = ObjectId::from_bytes(1_u64.to_be_bytes());
        let symbol = manifest::symbol("species").unwrap();
        let fact = ProjectionFact::Prototype {
            owner,
            edges: vec![ProjectionEdge::WellKnownSymbol(symbol)],
        };
        let outcomes: Vec<_> = projection_obligations(&fact)
            .unwrap()
            .into_iter()
            .zip([Status::HeaderPresent, Status::IntrinsicValid])
            .collect();
        assert_eq!(
            encode_receipt(&fact, &outcomes, &[Gap::PrototypeChain])
                .unwrap_err()
                .kind,
            StoreErrorKind::Corrupt,
        );
    }

    #[test]
    fn current_guest_symbol_evidence_stays_outside_format_16_receipts() {
        let fact = ProjectionFact::NamedRoot {
            name: "symbol".into(),
            edges: vec![ProjectionEdge::DynamicSymbol(
                DynamicSymbolId::new(1).unwrap(),
            )],
        };
        let obligation = projection_obligations(&fact).unwrap().remove(0);
        assert!(encode_receipt(
            &fact,
            &[(obligation, Status::GuestSymbolMetadataPresent)],
            &[]
        )
        .is_err());
    }

    #[test]
    fn rejects_invalid_bytes_and_semantically_impossible_role_sequences() {
        let malformed: &[&[u8]] = &[
            &[],
            &[2, 0, 0],
            &[1, 5, 0],
            &[1, 0, 0, 0],
            &[1, 1, 0, 1],
            &[1, 0, 3],
            &[1, 0, 16],
            &[1, 1, 0, 0, 1],
            &[1, 1, 0, 1, 0],
            &[1, 1, 0, 1, 7],
            &[1, 1, 0, 1, 4],
            &[1, 1, 1, 1, 1],
            &[1, 1, 2, 5, 2],
            &[1, 3, 2, 4, 1, 7, 1, 6, 1],
            &[1, 1, 4, 2, 1],
            &[1, 1, 8, 9, 6],
        ];
        for bytes in malformed {
            assert_eq!(
                decode_receipt(bytes).unwrap_err().kind,
                StoreErrorKind::Corrupt
            );
        }
    }
}
