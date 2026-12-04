//! Read-only projection of selected guest reference paths into a separate native workspace.

use std::{num::NonZeroU128, path::Path};

use pigiron_consumer_pin_codec::{
    decode_issued, decode_lineage, decode_pin, decode_pin_key, ISSUED_KEY, LINEAGE_KEY,
};

use rusqlite::{Statement, StatementStatus};

use super::{
    mark::NodeId, projection::verify_point, InventoryBookmarkProgress, InventoryBudget,
    InventoryWork, LogicalInventoryCursor, LogicalInventoryProgress, SqliteStore,
};
use crate::{
    heap::{
        projection::{
            classify_projection_point,
            targets::{ProjectionObligationRole as Role, ProjectionObligationStatus as Status},
            ProjectionClassification, ProjectionDescriptorKind, ProjectionEdge, ProjectionFact,
            ProjectionPropertyKey,
        },
        ObjectId,
    },
    store::{
        problem, PointKey, Space, StoreError, StoreErrorKind,
        BIGINT_COMPARISONS_CONSUMER_MESSAGE_DELIVERY_FORMAT,
    },
};

mod mark;
mod pins;
mod store;
pub use mark::{Frozen, PositiveMark, PositiveMarkStep, Witness};
pub use pins::PendingResumeInspection;
pub use store::{Binding, Phase, PinBinding, PinWitness, Position};
use store::{Classification, Disposition, Scratch, PIN_CANDIDATE};

/// A deferred step leaves the durable position unchanged. An uncertain scratch
/// transaction requires reopening and observing the durable position.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum StepError {
    Deferred,
    Store(StoreError),
    Uncertain(StoreError),
}

impl From<StoreError> for StepError {
    fn from(value: StoreError) -> Self {
        Self::Store(value)
    }
}
pub type StepResult<T> = Result<T, StepError>;

/// Combined source, processing and scratch grant for a single operation.
/// The work includes unsuccessful probes and any step that subsequently defers.
pub struct Meter {
    limit: InventoryBudget,
    used: InventoryWork,
}

impl Meter {
    pub fn new(limit: InventoryBudget) -> Self {
        Self {
            limit,
            used: InventoryWork::default(),
        }
    }

    pub fn work(&self) -> InventoryWork {
        self.used
    }

    pub fn remaining(&self) -> InventoryBudget {
        InventoryBudget {
            record_operations: self.limit.record_operations - self.used.record_operations,
            logical_bytes: self.limit.logical_bytes - self.used.logical_bytes,
        }
    }

    fn debit(&mut self, operations: u64, bytes: u64) -> StepResult<()> {
        let left = self.remaining();
        if self.limit.record_operations == 0
            || self.limit.logical_bytes == 0
            || left.record_operations < operations
            || left.logical_bytes < bytes
        {
            return Err(StepError::Deferred);
        }
        self.used.record_operations += operations;
        self.used.logical_bytes += bytes;
        Ok(())
    }

    fn counters(&mut self, work: InventoryWork) -> Result<(), StoreError> {
        let add = |a: u64, b| {
            a.checked_add(b).ok_or_else(|| {
                problem(
                    StoreErrorKind::Corrupt,
                    "positive projection counter overflow",
                )
            })
        };
        self.used = InventoryWork {
            vm_steps: add(self.used.vm_steps, work.vm_steps)?,
            fullscan_steps: add(self.used.fullscan_steps, work.fullscan_steps)?,
            schema_fullscan_steps: add(
                self.used.schema_fullscan_steps,
                work.schema_fullscan_steps,
            )?,
            sorts: add(self.used.sorts, work.sorts)?,
            autoindex_rows: add(self.used.autoindex_rows, work.autoindex_rows)?,
            ..self.used
        };
        Ok(())
    }

    fn absorb(&mut self, work: InventoryWork) -> StepResult<()> {
        self.debit(work.record_operations, work.logical_bytes)?;
        self.counters(work)?;
        Ok(())
    }

    fn observe_scratch(
        &mut self,
        statement: &Statement<'_>,
        schema: bool,
    ) -> Result<(), StoreError> {
        let count = |status| u64::from(statement.reset_status(status) as u32);
        let scans = count(StatementStatus::FullscanStep);
        self.counters(InventoryWork {
            vm_steps: count(StatementStatus::VmStep),
            fullscan_steps: if schema { 0 } else { scans },
            schema_fullscan_steps: if schema { scans } else { 0 },
            sorts: count(StatementStatus::Sort),
            autoindex_rows: count(StatementStatus::AutoIndex),
            ..InventoryWork::default()
        })
    }
}

/// A stable node in this projection contains a guest ObjectId verbatim.
pub fn object_node(object: ObjectId) -> StepResult<NodeId> {
    if object.to_bytes() == [0; 8] {
        return Err(corrupt("zero projection object"));
    }
    let mut id = [0u8; 32];
    id[0] = 1;
    id[24..].copy_from_slice(&object.to_bytes());
    Ok(NodeId(id))
}

pub fn node_object(node: NodeId) -> StepResult<ObjectId> {
    let id = ObjectId::from_bytes(node.0[24..].try_into().expect("fixed-width node"));
    if object_node(id)? != node {
        return Err(corrupt("invalid projection object node"));
    }
    Ok(id)
}

fn corrupt(message: &str) -> StepError {
    problem(StoreErrorKind::Corrupt, message).into()
}

fn source_path(binding: &Binding, source: &SqliteStore, meter: &mut Meter) -> StepResult<()> {
    if matches!(source.layout, super::Layout::WeakCollections) {
        return Err(crate::store::incompatible_format().into());
    }
    let width = binding.path.as_os_str().as_encoded_bytes().len() as u64;
    meter.debit(1, width)?;
    if binding.head.format_version != BIGINT_COMPARISONS_CONSUMER_MESSAGE_DELIVERY_FORMAT {
        return Err(problem(
            StoreErrorKind::UnsupportedFormat,
            "unsupported positive projection tuple",
        )
        .into());
    }
    if !binding.path.is_absolute()
        || binding.path.as_os_str().as_encoded_bytes() != source.path.as_os_str().as_encoded_bytes()
    {
        return Err(problem(
            StoreErrorKind::Stale,
            "positive projection source path mismatch",
        )
        .into());
    }
    Ok(())
}

fn prove_source(
    source: &SqliteStore,
    binding: &Binding,
    enrollment: Option<[u8; 32]>,
    meter: &mut Meter,
) -> StepResult<()> {
    source_path(binding, source, meter)?;
    if let Some(enrollment) = enrollment {
        return pins::prove_enrollment(source, &binding.head, enrollment, meter);
    }
    let (proof, work) = source.with_committed_read(&binding.head, meter.remaining(), |read| {
        source.check_logical_inventory_layout(&binding.head, true, read)
    });
    meter.absorb(work)?;
    if proof? == Some(true) {
        Ok(())
    } else {
        Err(StepError::Deferred)
    }
}

fn bookmark<T>(result: Result<InventoryBookmarkProgress<T>, StoreError>) -> StepResult<T> {
    match result? {
        InventoryBookmarkProgress::Ready(value) => Ok(value),
        InventoryBookmarkProgress::Deferred => Err(StepError::Deferred),
    }
}

const ROOT: u8 = 1;
const DESCRIPTOR: u8 = 2;
const WRAPPER: u8 = 3;
const SCALAR: u8 = 4;

fn stage_kind(fact: &ProjectionFact) -> Option<u8> {
    match fact {
        ProjectionFact::NamedRoot { edges, .. }
            if matches!(edges.as_slice(), [ProjectionEdge::Object(_)]) =>
        {
            Some(ROOT)
        }
        ProjectionFact::Property {
            kind: ProjectionDescriptorKind::Data,
            key: ProjectionPropertyKey::String(_),
            edges,
            ..
        } if matches!(edges.as_slice(), [ProjectionEdge::Object(_)]) => Some(DESCRIPTOR),
        ProjectionFact::BigIntWrapper { .. } => Some(WRAPPER),
        ProjectionFact::BigIntData { .. } => Some(SCALAR),
        _ => None,
    }
}

enum ProtectedPoint {
    Lineage,
    Issued,
    Pin(NonZeroU128),
}

impl ProtectedPoint {
    fn from_key(key: &PointKey) -> Result<Option<Self>, StoreError> {
        if !key.key.starts_with(b"consumer-invoke-1/") {
            return Ok(None);
        }
        if key.space != Space::Root {
            return Err(problem(
                StoreErrorKind::Corrupt,
                "misplaced consumer projection point",
            ));
        }
        Ok(Some(match key.key.as_slice() {
            LINEAGE_KEY => Self::Lineage,
            ISSUED_KEY => Self::Issued,
            bytes => Self::Pin(decode_pin_key(bytes).ok_or_else(|| {
                problem(StoreErrorKind::Corrupt, "invalid consumer projection key")
            })?),
        }))
    }

    fn check_width(key: &PointKey, width: u64) -> Result<(), StoreError> {
        let expected = match Self::from_key(key)? {
            None => return Ok(()),
            Some(Self::Lineage) => 33,
            Some(Self::Issued) => 17,
            Some(Self::Pin(_)) => 42,
        };
        if width != expected {
            return Err(problem(
                StoreErrorKind::Corrupt,
                "invalid consumer projection width",
            ));
        }
        Ok(())
    }

    fn classify(&self, value: &[u8], enrollment: [u8; 32]) -> StepResult<Classification> {
        match self {
            Self::Pin(_) => decode_pin(value).map(|_| Classification::Candidate(PIN_CANDIDATE)),
            Self::Issued => decode_issued(value).map(|_| Classification::Blocked),
            Self::Lineage => match decode_lineage(value) {
                Some(lineage) if lineage != enrollment => {
                    return Err(problem(
                        StoreErrorKind::Conflict,
                        "consumer projection enrollment differs",
                    )
                    .into())
                }
                Some(_) => Some(Classification::Blocked),
                None => None,
            },
        }
        .ok_or_else(|| corrupt("malformed consumer projection point"))
    }
}

fn classify_candidate(
    key: &PointKey,
    value: &[u8],
    format: &str,
    enrollment: Option<[u8; 32]>,
    width: u64,
) -> StepResult<Classification> {
    if let Some(lineage) = enrollment {
        if let Some(point) = ProtectedPoint::from_key(key)? {
            return point.classify(value, lineage);
        }
    }
    let width = usize::try_from(width).map_err(|_| corrupt("point width overflow"))?;
    let ProjectionClassification::Fact(fact) =
        classify_projection_point(format, key, value, width)?
    else {
        return Err(StepError::Deferred);
    };
    Ok(stage_kind(&fact).map_or(Classification::Blocked, Classification::Candidate))
}

/// The source database is always read at an exact committed head. Only the
/// separately named scratch database advances when this handle is stepped.
pub struct PositiveProjection {
    scratch: Scratch,
}

impl PositiveProjection {
    pub fn initialize(
        path: &Path,
        binding: &Binding,
        source: &SqliteStore,
        meter: &mut Meter,
    ) -> StepResult<Self> {
        prove_source(source, binding, None, meter)?;
        Ok(Self {
            scratch: Scratch::initialize(path, binding, meter)?,
        })
    }

    pub fn open(path: &Path, binding: &Binding, meter: &mut Meter) -> StepResult<Self> {
        Ok(Self {
            scratch: Scratch::open(path, binding, meter)?,
        })
    }

    /// Start a separate proof under consumer enrollment supplied by the trusted host.
    pub fn initialize_pins(
        path: &Path,
        binding: &PinBinding,
        source: &SqliteStore,
        meter: &mut Meter,
    ) -> StepResult<Self> {
        prove_source(source, &binding.projection, Some(binding.lineage), meter)?;
        Ok(Self {
            scratch: Scratch::initialize_pins(path, binding, meter)?,
        })
    }

    pub fn open_pins(path: &Path, binding: &PinBinding, meter: &mut Meter) -> StepResult<Self> {
        Ok(Self {
            scratch: Scratch::open_pins(path, binding, meter)?,
        })
    }

    pub fn position(&self, binding: &Binding, meter: &mut Meter) -> StepResult<Position> {
        self.scratch.position(binding, meter)
    }

    /// Acquire or verify at most one logical source point, or advance a phase.
    pub fn step(
        &mut self,
        source: &SqliteStore,
        binding: &Binding,
        meter: &mut Meter,
    ) -> StepResult<Position> {
        prove_source(source, binding, self.scratch.pin_lineage(), meter)?;
        let position = self.scratch.position(binding, meter)?;
        match position.phase {
            Phase::Inventory => self.inventory(source, binding, &position, meter),
            Phase::Verify => self.verify(source, binding, &position, meter),
            Phase::Frozen => Ok(position),
        }
    }

    fn inventory(
        &mut self,
        source: &SqliteStore,
        binding: &Binding,
        position: &Position,
        meter: &mut Meter,
    ) -> StepResult<Position> {
        let head = &binding.head;
        let token = binding.source;
        let mut cursor: Option<LogicalInventoryCursor> = None;
        if let Some(saved) = &position.cursor {
            let restored =
                source.restore_logical_inventory_bookmark(head, token, saved, meter.remaining());
            meter.absorb(restored.work)?;
            cursor = Some(bookmark(restored.progress)?);
        }
        let enrollment = self.scratch.pin_lineage();
        let next = if enrollment.is_some() {
            source.inventory_next_checked(
                head,
                token,
                cursor.as_ref(),
                meter.remaining(),
                ProtectedPoint::check_width,
            )
        } else {
            source.logical_inventory_next(head, token, cursor.as_ref(), meter.remaining())
        };
        meter.absorb(next.work)?;
        let (cursor, point) = match next.progress? {
            LogicalInventoryProgress::Deferred => return Err(StepError::Deferred),
            LogicalInventoryProgress::Exhausted => {
                return self.scratch.stage(binding, position, None, None, meter)
            }
            LogicalInventoryProgress::Advanced(cursor) => (cursor, None),
            LogicalInventoryProgress::Point { cursor, key, value } => {
                let width = (key.key.len() as u64)
                    .checked_add(value.len() as u64)
                    .and_then(|bytes| bytes.checked_add(1))
                    .ok_or_else(|| corrupt("point width overflow"))?;
                meter.debit(1, width)?;
                let class =
                    classify_candidate(&key, &value, &head.format_version, enrollment, width)?;
                (cursor, Some((key, class)))
            }
        };
        let captured = source.logical_inventory_bookmark(head, token, &cursor, meter.remaining());
        meter.absorb(captured.work)?;
        let bytes = bookmark(captured.progress)?;
        self.scratch.stage(
            binding,
            position,
            Some(&bytes),
            point.as_ref().map(|(k, c)| (k, *c)),
            meter,
        )
    }

    fn verify(
        &mut self,
        source: &SqliteStore,
        binding: &Binding,
        position: &Position,
        meter: &mut Meter,
    ) -> StepResult<Position> {
        use super::projection::ProjectionVerificationProgress;
        let Some(candidate) = self.scratch.next_candidate(binding, meter)? else {
            // Recheck the source immediately before attempting to freeze.
            prove_source(source, binding, self.scratch.pin_lineage(), meter)?;
            return self.scratch.freeze(binding, position, meter);
        };
        if candidate.kind == PIN_CANDIDATE {
            let Some(ProtectedPoint::Pin(serial)) = ProtectedPoint::from_key(&candidate.key)?
            else {
                return Err(corrupt("invalid staged consumer pin key"));
            };
            let lineage = self
                .scratch
                .pin_lineage()
                .ok_or_else(|| corrupt("unexpected staged consumer pin"))?;
            let witness = match pins::verify(source, &binding.head, lineage, serial, meter)? {
                pins::PinOutcome::Missing => {
                    return Err(corrupt("inventoried consumer pin disappeared"))
                }
                pins::PinOutcome::Blocker(_) => None,
                pins::PinOutcome::Verified(pin) => Some(PinWitness {
                    resolver: pin.resolver,
                    promise: pin.promise,
                    gate: pin.gate,
                    origin: pin.origin,
                    home: pin.home,
                }),
            };
            return self
                .scratch
                .verify_pin(binding, position, &candidate, witness, meter);
        }
        let checked = verify_point(source, &binding.head, &candidate.key, meter.remaining());
        meter.absorb(checked.work)?;
        let (fact, outcomes, gaps) = match checked.progress? {
            ProjectionVerificationProgress::Deferred => return Err(StepError::Deferred),
            ProjectionVerificationProgress::Missing => {
                return Err(corrupt("inventoried source point disappeared"))
            }
            ProjectionVerificationProgress::Point {
                fact,
                outcomes,
                coverage_gaps,
            } => (fact, outcomes, coverage_gaps),
        };
        if stage_kind(&fact) != Some(candidate.kind) {
            return Err(corrupt("projection candidate changed role"));
        }
        let has = |role, owner, status| {
            outcomes.iter().any(|(check, actual)| {
                check.role == role
                    && check.target == ProjectionEdge::Object(owner)
                    && *actual == status
            })
        };
        let issued = |object| has(Role::ObjectAllocation, object, Status::ObjectIssued);
        let wrapper_issued = |object| {
            has(
                Role::BigIntWrapperAllocation,
                object,
                Status::BigIntWrapperIssued,
            )
        };
        let disposition = match fact {
            ProjectionFact::NamedRoot { edges, .. } => {
                let target = single_object(&edges)?;
                if issued(target) && has(Role::RootValue, target, Status::HeaderPresent) {
                    Some(Disposition::Root(object_node(target)?))
                } else {
                    None
                }
            }
            ProjectionFact::Property { owner, edges, .. } => {
                let target = single_object(&edges)?;
                if issued(owner)
                    && issued(target)
                    && has(Role::DescriptorOwner, owner, Status::HeaderPresent)
                    && has(Role::DescriptorValue, target, Status::HeaderPresent)
                {
                    Some(Disposition::Edge {
                        source: object_node(owner)?,
                        target: object_node(target)?,
                    })
                } else {
                    None
                }
            }
            ProjectionFact::BigIntData { owner }
                if wrapper_issued(owner)
                    && has(
                        Role::BigIntWrapperOwner,
                        owner,
                        Status::BigIntWrapperOwnerPresent,
                    ) =>
            {
                Some(Disposition::Wrapper {
                    owner: object_node(owner)?,
                })
            }
            ProjectionFact::BigIntWrapper { owner }
                if wrapper_issued(owner)
                    && has(Role::BigIntData, owner, Status::BigIntDataPresent) =>
            {
                Some(Disposition::Clear)
            }
            _ => None,
        };
        let blocked = disposition.is_none() || !gaps.is_empty();
        self.scratch.verify(
            binding,
            position,
            &candidate,
            disposition.unwrap_or(Disposition::Clear),
            blocked,
            meter,
        )
    }
}

fn single_object(edges: &[ProjectionEdge]) -> StepResult<ObjectId> {
    match edges {
        [ProjectionEdge::Object(id)] => Ok(*id),
        _ => Err(corrupt("expected one projected object")),
    }
}
