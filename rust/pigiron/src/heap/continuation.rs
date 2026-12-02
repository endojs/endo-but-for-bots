//! Point records for suspended Script activations.

use pigiron_promise_jobs::{
    CapabilityId, CompartmentId, Completion, ContinuationId, PromiseId, PromiseState, Reaction,
    ReactionAction, ReactionBranch,
};

use super::{
    corrupt, decode_value_for_profile, encode_value, promise::MAX_VALUE_BYTES, tagged, u32_record,
    u64_record, Heap, Native, ObjectId, ObjectKind, Value,
};
use crate::store::{
    Change, PointKey, Space, StoreError, StoreGroup, BINDINGS_FORMAT, BINDING_PATTERNS_FORMAT,
    EXCEPTION_FORMAT, ITERATORS_FORMAT, MAP_ITERATION_FORMAT, PROMISE_METHODS_FORMAT,
    STRING_ITERATORS_FORMAT,
};

/// Check a verifier-approved operand representation after normal Value decoding.
pub(crate) fn check_expression_operand(
    kind: crate::compiler::ExpressionOperandKind,
    value: &Value,
) -> Result<(), StoreError> {
    use crate::compiler::ExpressionOperandKind::*;
    let allowed = match kind {
        MemberReceiver => !matches!(value, Value::Undefined | Value::Null),
        PropertyKey | MemberKey => matches!(
            value,
            Value::String(_) | Value::Symbol(_) | Value::DynamicSymbol(_)
        ),
        RawSuperBase => matches!(value, Value::Object(_) | Value::Native(_) | Value::Null),
        CanonicalSuperBase => matches!(value, Value::Object(_) | Value::Native(_)),
        ForInYield => matches!(value, Value::String(_)),
        RawSuperKey | ForOfYield => true,
    };
    if !allowed {
        return Err(corrupt("invalid continuation expression operand"));
    }
    Ok(())
}

const HEADER_BYTES: usize = 101;
const PROTECTED_HEADER_BYTES: usize = HEADER_BYTES + 4;
const ITERATOR_HEADER_BYTES: usize = PROTECTED_HEADER_BYTES + 4;
const PATTERN_HEADER_BYTES: usize = ITERATOR_HEADER_BYTES + 8;
const FOR_IN_HEADER_BYTES: usize = PATTERN_HEADER_BYTES + 4;
const SPREAD_HEADER_BYTES: usize = FOR_IN_HEADER_BYTES + 4;
const OBJECT_LITERAL_HEADER_BYTES: usize = SPREAD_HEADER_BYTES + 4;
const OBJECT_LITERAL_SLOT_BYTES: usize = 16;
const OBJECT_LITERAL_OWNER_BYTES: usize = 12;
const SPREAD_SLOT_BYTES: usize = 12;
const FOR_IN_SLOT_BYTES: usize = 12;
const FOR_OF_PREFIX_BYTES: usize = 9;
pub(crate) const MAX_FOR_OF_LOOPS: u32 = 256;
const PENDING_PREFIX_BYTES: usize = 9;
const MAX_SCOPES: u32 = 256 + 1 + 256;
const MAX_OPERANDS: u32 = 1_024;
const MAX_COMPLETIONS: u32 = 1_024;
const MAX_PENDING: u32 = 256;
const NO_TARGET: u32 = u32::MAX;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ResumeOwner {
    PendingReaction(u64),
    RunnableJob(u64),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct SuspendedHeader {
    pub artifact: [u8; 32],
    pub function: u32,
    pub await_offset: u32,
    pub callee: ObjectId,
    pub home: CompartmentId,
    pub global: ObjectId,
    pub result: CapabilityId,
    pub awaited: PromiseId,
    pub owner: ResumeOwner,
    pub scope_count: u32,
    pub operand_count: u32,
    pub saved_completion_count: u32,
    /// Present only in the protected-region checkpoint format.
    pub pending_count: Option<u32>,
    pub loop_count: u32,
    pub for_in_count: u32,
    pub pattern_count: u32,
    pub reference_count: u32,
    pub spread_count: u32,
    pub literal_count: u32,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PendingKind {
    Normal,
    Return,
    Throw,
    Break(u32),
    Continue(u32),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PendingCompletion {
    pub region: u32,
    pub kind: PendingKind,
    pub value: Option<Value>,
}

/// An open iterator record at a verified for-of acquisition site.
pub(crate) struct SuspendedLoop {
    pub acquire_offset: u32,
    pub iterator: Value,
    pub next: Value,
}

pub(crate) struct SuspendedForIn {
    pub acquire_offset: u32,
    pub enumeration: u64,
}

impl SuspendedForIn {
    fn encode(&self) -> Result<Vec<u8>, StoreError> {
        let enumeration = self.enumeration.to_be_bytes();
        nonzero_word(&enumeration)?;
        let mut record = self.acquire_offset.to_be_bytes().to_vec();
        record.extend(enumeration);
        Ok(record)
    }

    pub(crate) fn decode(record: &[u8]) -> Result<Self, StoreError> {
        if record.len() != FOR_IN_SLOT_BYTES {
            return Err(corrupt("invalid async for-in slot length"));
        }
        Ok(Self {
            acquire_offset: u32_record(&record[..4])?,
            enumeration: nonzero_word(&record[4..])?,
        })
    }
}

pub(crate) enum SuspendedPattern {
    Open(SuspendedLoop),
    Done { acquire_offset: u32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReferenceBase {
    Scope(ObjectId),
    Global,
    Unresolvable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct SuspendedSpread {
    pub begin_offset: u32,
    pub builder: u64,
}

impl SuspendedSpread {
    fn encode(self) -> Result<Vec<u8>, StoreError> {
        let mut record = Vec::with_capacity(SPREAD_SLOT_BYTES);
        record.extend(self.begin_offset.to_be_bytes());
        record.extend(self.builder.to_be_bytes());
        Self::decode(&record)?;
        Ok(record)
    }

    pub(crate) fn decode(record: &[u8]) -> Result<Self, StoreError> {
        if record.len() != SPREAD_SLOT_BYTES {
            return Err(corrupt("invalid continuation spread slot length"));
        }
        Ok(Self {
            begin_offset: u32_record(&record[..4])?,
            builder: nonzero_word(&record[4..])?,
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct SuspendedObjectLiteral {
    pub begin_offset: u32,
    pub operand: u32,
    pub target: ObjectId,
}

impl SuspendedObjectLiteral {
    fn encode(self) -> Vec<u8> {
        let mut record = Vec::with_capacity(OBJECT_LITERAL_SLOT_BYTES);
        record.extend(self.begin_offset.to_be_bytes());
        record.extend(self.operand.to_be_bytes());
        record.extend(self.target.to_bytes());
        record
    }

    pub(crate) fn decode(record: &[u8]) -> Result<Self, StoreError> {
        if record.len() != OBJECT_LITERAL_SLOT_BYTES {
            return Err(corrupt("invalid continuation object literal slot length"));
        }
        let operand = u32_record(&record[4..8])?;
        if operand >= MAX_OPERANDS {
            return Err(corrupt("invalid continuation object literal operand"));
        }
        Ok(Self {
            begin_offset: u32_record(&record[..4])?,
            operand,
            target: ObjectId::read(&record[8..])?,
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ObjectLiteralOwner {
    pub frame: ContinuationId,
    pub slot: u32,
}

impl ObjectLiteralOwner {
    fn encode(self) -> Vec<u8> {
        let mut record = Vec::with_capacity(OBJECT_LITERAL_OWNER_BYTES);
        record.extend(self.frame.0.to_be_bytes());
        record.extend(self.slot.to_be_bytes());
        record
    }

    pub(crate) fn decode(record: &[u8]) -> Result<Self, StoreError> {
        if record.len() != OBJECT_LITERAL_OWNER_BYTES {
            return Err(corrupt("invalid object literal owner record length"));
        }
        let slot = u32_record(&record[8..])?;
        if slot >= MAX_PENDING {
            return Err(corrupt("invalid object literal owner slot"));
        }
        Ok(Self {
            frame: ContinuationId(nonzero_word(&record[..8])?),
            slot,
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct SuspendedReference {
    pub resolve_offset: u32,
    pub base: ReferenceBase,
}

pub(crate) struct EncodedLoop {
    record: Vec<u8>,
    next_start: usize,
}

/// Authorization to remove the frame in the same update as its validated job.
pub(crate) struct ValidatedResume {
    id: ContinuationId,
    header: SuspendedHeader,
}

impl ValidatedResume {
    pub(crate) fn consume_changes(self) -> Vec<Change> {
        self.header.consume_changes(self.id)
    }
}

pub(crate) struct Suspended {
    pub header: SuspendedHeader,
    pub receiver: Value,
    pub scopes: Vec<Option<ObjectId>>,
    pub operands: Vec<Value>,
    pub completion: Option<Value>,
    pub saved_completions: Vec<Option<Value>>,
    pub pending: Vec<PendingCompletion>,
    pub loops: Vec<SuspendedLoop>,
    pub for_in: Vec<SuspendedForIn>,
    pub spreads: Vec<SuspendedSpread>,
    pub object_literals: Vec<SuspendedObjectLiteral>,
    pub patterns: Vec<SuspendedPattern>,
    pub references: Vec<SuspendedReference>,
}

impl SuspendedHeader {
    fn encode(self) -> Vec<u8> {
        let patterns = self.pattern_count != 0 || self.reference_count != 0;
        let literals = self.literal_count != 0;
        let spreads = self.spread_count != 0 || literals;
        let has_for_in = self.for_in_count != 0 || spreads;
        let mut record = Vec::with_capacity(if literals {
            OBJECT_LITERAL_HEADER_BYTES
        } else if spreads {
            SPREAD_HEADER_BYTES
        } else if has_for_in {
            FOR_IN_HEADER_BYTES
        } else if patterns {
            PATTERN_HEADER_BYTES
        } else if self.loop_count != 0 {
            ITERATOR_HEADER_BYTES
        } else if self.pending_count.is_some() {
            PROTECTED_HEADER_BYTES
        } else {
            HEADER_BYTES
        });
        record.extend(self.artifact);
        record.extend(self.function.to_be_bytes());
        record.extend(self.await_offset.to_be_bytes());
        record.extend(self.callee.to_bytes());
        record.extend(self.home.0.to_be_bytes());
        record.extend(self.global.to_bytes());
        record.extend(self.result.0.to_be_bytes());
        record.extend(self.awaited.0.to_be_bytes());
        let (tag, index) = match self.owner {
            ResumeOwner::PendingReaction(index) => (0, index),
            ResumeOwner::RunnableJob(index) => (1, index),
        };
        record.push(tag);
        record.extend(index.to_be_bytes());
        record.extend(self.scope_count.to_be_bytes());
        record.extend(self.operand_count.to_be_bytes());
        record.extend(self.saved_completion_count.to_be_bytes());
        if let Some(count) = self.pending_count {
            record.extend(count.to_be_bytes());
        }
        if has_for_in || patterns || self.loop_count != 0 {
            record.extend(self.loop_count.to_be_bytes());
        }
        if has_for_in || patterns {
            record.extend(self.pattern_count.to_be_bytes());
            record.extend(self.reference_count.to_be_bytes());
        }
        if has_for_in {
            record.extend(self.for_in_count.to_be_bytes());
        }
        if spreads {
            record.extend(self.spread_count.to_be_bytes());
        }
        if literals {
            record.extend(self.literal_count.to_be_bytes());
        }
        record
    }

    pub(crate) fn decode(bytes: &[u8]) -> Result<Self, StoreError> {
        let protected = matches!(
            bytes.len(),
            PROTECTED_HEADER_BYTES
                | ITERATOR_HEADER_BYTES
                | PATTERN_HEADER_BYTES
                | FOR_IN_HEADER_BYTES
                | SPREAD_HEADER_BYTES
                | OBJECT_LITERAL_HEADER_BYTES
        );
        let literals = bytes.len() == OBJECT_LITERAL_HEADER_BYTES;
        let spreads = bytes.len() == SPREAD_HEADER_BYTES || literals;
        let has_for_in = bytes.len() == FOR_IN_HEADER_BYTES || spreads;
        let has_loops = matches!(
            bytes.len(),
            ITERATOR_HEADER_BYTES
                | PATTERN_HEADER_BYTES
                | FOR_IN_HEADER_BYTES
                | SPREAD_HEADER_BYTES
                | OBJECT_LITERAL_HEADER_BYTES
        );
        let patterns = bytes.len() == PATTERN_HEADER_BYTES || has_for_in;
        if !protected && bytes.len() != HEADER_BYTES {
            return Err(corrupt("invalid async frame header length"));
        }
        let pending_count = if protected {
            Some(u32_record(&bytes[101..105])?)
        } else {
            None
        };
        let loop_count = if has_loops {
            u32_record(&bytes[105..109])?
        } else {
            0
        };
        let (pattern_count, reference_count) = if patterns {
            (u32_record(&bytes[109..113])?, u32_record(&bytes[113..117])?)
        } else {
            (0, 0)
        };
        let for_in_count = if has_for_in {
            u32_record(&bytes[117..121])?
        } else {
            0
        };
        let spread_count = if spreads {
            u32_record(&bytes[121..125])?
        } else {
            0
        };
        let literal_count = if literals {
            u32_record(&bytes[125..129])?
        } else {
            0
        };
        if loop_count > MAX_FOR_OF_LOOPS
            || spread_count > MAX_PENDING
            || (bytes.len() == SPREAD_HEADER_BYTES && spread_count == 0)
            || (literals && !(1..=MAX_PENDING).contains(&literal_count))
            || for_in_count > MAX_FOR_OF_LOOPS
            || (bytes.len() == FOR_IN_HEADER_BYTES && for_in_count == 0)
            || pattern_count > MAX_PENDING
            || reference_count > MAX_PENDING
            || (bytes.len() == ITERATOR_HEADER_BYTES && loop_count == 0)
            || (bytes.len() == PATTERN_HEADER_BYTES && pattern_count == 0 && reference_count == 0)
        {
            return Err(corrupt("invalid async frame iterator or binding counts"));
        }
        let index = u64_record(&bytes[81..89])?;
        let owner = match bytes[80] {
            0 if index < super::promise::MAX_PROMISE_REACTIONS => {
                ResumeOwner::PendingReaction(index)
            }
            1 => ResumeOwner::RunnableJob(index),
            _ => return Err(corrupt("invalid async frame owner")),
        };
        let header = Self {
            artifact: bytes[..32].try_into().expect("artifact address range"),
            function: u32_record(&bytes[32..36])?,
            await_offset: u32_record(&bytes[36..40])?,
            callee: ObjectId::read(&bytes[40..48])?,
            home: CompartmentId(u64_record(&bytes[48..56])?),
            global: ObjectId::read(&bytes[56..64])?,
            result: CapabilityId(nonzero_word(&bytes[64..72])?),
            awaited: PromiseId(nonzero_word(&bytes[72..80])?),
            owner,
            scope_count: u32_record(&bytes[89..93])?,
            operand_count: u32_record(&bytes[93..97])?,
            saved_completion_count: u32_record(&bytes[97..101])?,
            pending_count,
            loop_count,
            for_in_count,
            pattern_count,
            reference_count,
            spread_count,
            literal_count,
        };
        if header.function == 0
            || header.scope_count > MAX_SCOPES
            || header.operand_count > MAX_OPERANDS
            || literal_count > header.operand_count
            || header.saved_completion_count > MAX_COMPLETIONS
            || header.pending_count.is_some_and(|count| {
                count > MAX_PENDING
                    || count
                        + loop_count
                        + pattern_count
                        + for_in_count
                        + spread_count
                        + literal_count
                        > MAX_PENDING
            })
        {
            return Err(corrupt("invalid async frame dimensions"));
        }
        Ok(header)
    }

    fn consume_changes(self, id: ContinuationId) -> Vec<Change> {
        let mut changes = vec![Change::Delete(root_key(id)), Change::Delete(frame_key(id))];
        changes.extend((0..self.scope_count).map(|index| Change::Delete(scope_key(id, index))));
        changes.extend(
            (0..2 + self.operand_count + self.saved_completion_count)
                .map(|index| Change::Delete(value_key(id, index))),
        );
        changes.extend(
            (0..self.pending_count.unwrap_or(0))
                .map(|index| Change::Delete(pending_key(id, index))),
        );
        changes.extend((0..self.for_in_count).map(|index| Change::Delete(for_in_key(id, index))));
        changes.extend((0..self.loop_count).map(|index| Change::Delete(for_of_key(id, index))));
        changes.extend((0..self.pattern_count).map(|i| Change::Delete(pattern_key(id, i))));
        changes.extend((0..self.spread_count).map(|i| Change::Delete(spread_key(id, i))));
        changes.extend((0..self.reference_count).map(|i| Change::Delete(reference_key(id, i))));
        changes
    }
}

impl Suspended {
    pub(crate) fn changes(&self, id: ContinuationId) -> Result<Vec<Change>, StoreError> {
        require_continuation_id(id)?;
        let header = self.header.encode();
        SuspendedHeader::decode(&header)?;
        if self.scopes.len() != self.header.scope_count as usize
            || self.operands.len() != self.header.operand_count as usize
            || self.saved_completions.len() != self.header.saved_completion_count as usize
            || self.pending.len() != self.header.pending_count.unwrap_or(0) as usize
            || self.for_in.len() != self.header.for_in_count as usize
            || self.loops.len() != self.header.loop_count as usize
            || self.patterns.len() != self.header.pattern_count as usize
            || self.references.len() != self.header.reference_count as usize
            || self.spreads.len() != self.header.spread_count as usize
            || self.object_literals.len() != self.header.literal_count as usize
            || ((self.header.for_in_count != 0
                || self.header.loop_count != 0
                || self.header.pattern_count != 0
                || self.header.reference_count != 0
                || self.header.spread_count != 0
                || self.header.literal_count != 0)
                && self.header.pending_count.is_none())
        {
            return Err(corrupt("async frame slot counts differ from header"));
        }
        let mut changes = vec![
            Change::Put(root_key(id), vec![1]),
            Change::Put(frame_key(id), header),
            value_change(id, 0, &self.receiver, false)?,
        ];
        for (index, scope) in (0..).zip(&self.scopes) {
            let record = match scope {
                Some(scope) => {
                    let bytes = scope.to_bytes();
                    nonzero_word(&bytes)?;
                    tagged(1, bytes)
                }
                None => vec![0],
            };
            changes.push(Change::Put(scope_key(id, index), record));
        }
        for (index, operand) in (2..).zip(&self.operands) {
            changes.push(value_change(id, index, operand, false)?);
        }
        changes.push(optional_value_change(id, 1, self.completion.as_ref())?);
        for (index, completion) in (2 + self.header.operand_count..).zip(&self.saved_completions) {
            changes.push(optional_value_change(id, index, completion.as_ref())?);
        }
        for (index, pending) in (0..).zip(&self.pending) {
            changes.push(Change::Put(pending_key(id, index), pending.encode()?));
        }
        for (index, live) in (0..).zip(&self.loops) {
            changes.push(Change::Put(for_of_key(id, index), live.encode()?));
        }
        for (index, live) in (0..).zip(&self.patterns) {
            let bytes = match live {
                SuspendedPattern::Open(record) => record.encode()?,
                SuspendedPattern::Done { acquire_offset } => {
                    let mut bytes = acquire_offset.to_be_bytes().to_vec();
                    bytes.push(1);
                    bytes
                }
            };
            changes.push(Change::Put(pattern_key(id, index), bytes));
        }
        for (index, reference) in (0..).zip(&self.references) {
            let mut bytes = reference.resolve_offset.to_be_bytes().to_vec();
            match reference.base {
                ReferenceBase::Scope(scope) => {
                    bytes.push(0);
                    bytes.extend(scope.to_bytes());
                }
                ReferenceBase::Global => bytes.push(1),
                ReferenceBase::Unresolvable => bytes.push(2),
            }
            changes.push(Change::Put(reference_key(id, index), bytes));
        }
        for (index, slot) in (0..).zip(&self.spreads) {
            changes.push(Change::Put(spread_key(id, index), slot.encode()?));
        }
        for (index, live) in (0..).zip(&self.for_in) {
            changes.push(Change::Put(for_in_key(id, index), live.encode()?));
        }
        for (slot, literal) in (0..).zip(&self.object_literals) {
            changes.push(Change::Put(object_literal_key(id, slot), literal.encode()));
            changes.push(Change::Put(
                object_literal_owner_key(literal.target),
                ObjectLiteralOwner { frame: id, slot }.encode(),
            ));
        }
        Ok(changes)
    }
}

impl<G: StoreGroup> Heap<'_, G> {
    pub(crate) fn continuation_header(
        &mut self,
        id: ContinuationId,
    ) -> Result<SuspendedHeader, StoreError> {
        require_continuation_id(id)?;
        if self.required_frame_record(root_key(id), 1)? != [1] {
            return Err(corrupt("invalid async execution root"));
        }
        self.read_continuation_header(id)
    }

    fn read_continuation_header(
        &mut self,
        id: ContinuationId,
    ) -> Result<SuspendedHeader, StoreError> {
        let profile = self.script_profile();
        let size = if profile.has_object_rest_spread() {
            OBJECT_LITERAL_HEADER_BYTES
        } else if profile.has_spread() {
            SPREAD_HEADER_BYTES
        } else if profile.has_for_in() {
            FOR_IN_HEADER_BYTES
        } else if profile.has_patterns() {
            PATTERN_HEADER_BYTES
        } else if profile.has_iterators() {
            ITERATOR_HEADER_BYTES
        } else if profile.has_protected() {
            PROTECTED_HEADER_BYTES
        } else {
            HEADER_BYTES
        };
        let record = self.required_frame_record(frame_key(id), size)?;
        if record.len() != size
            && !(size >= ITERATOR_HEADER_BYTES && record.len() == PROTECTED_HEADER_BYTES)
            && !(size >= PATTERN_HEADER_BYTES && record.len() == ITERATOR_HEADER_BYTES)
            && !(size >= FOR_IN_HEADER_BYTES && record.len() == PATTERN_HEADER_BYTES)
            && !(size >= SPREAD_HEADER_BYTES && record.len() == FOR_IN_HEADER_BYTES)
            && !(size == OBJECT_LITERAL_HEADER_BYTES && record.len() == SPREAD_HEADER_BYTES)
        {
            return Err(corrupt(
                "async frame header does not match checkpoint format",
            ));
        }
        SuspendedHeader::decode(&record)
    }

    pub(crate) fn continuation_scope(
        &mut self,
        id: ContinuationId,
        index: u32,
    ) -> Result<Option<ObjectId>, StoreError> {
        match self
            .required_frame_record(scope_key(id, index), 9)?
            .as_slice()
        {
            [0] => Ok(None),
            [1, bytes @ ..] => Ok(Some(ObjectId::read(bytes)?)),
            _ => Err(corrupt("invalid async frame scope")),
        }
    }

    pub(crate) fn continuation_receiver(
        &mut self,
        id: ContinuationId,
    ) -> Result<Value, StoreError> {
        let bytes = self.required_frame_record(value_key(id, 0), MAX_VALUE_BYTES)?;
        self.required_frame_value(&bytes)
    }

    pub(crate) fn continuation_operand(
        &mut self,
        id: ContinuationId,
        index: u32,
    ) -> Result<Value, StoreError> {
        if index >= MAX_OPERANDS {
            return Err(corrupt("invalid async frame operand index"));
        }
        let bytes = self.required_frame_record(operand_key(id, index), MAX_VALUE_BYTES)?;
        self.required_frame_value(&bytes)
    }

    pub(crate) fn continuation_completion(
        &mut self,
        id: ContinuationId,
    ) -> Result<Option<Value>, StoreError> {
        self.optional_frame_value(id, 1)
    }

    pub(crate) fn continuation_saved_completion(
        &mut self,
        id: ContinuationId,
        operand_count: u32,
        index: u32,
    ) -> Result<Option<Value>, StoreError> {
        if operand_count > MAX_OPERANDS || index >= MAX_COMPLETIONS {
            return Err(corrupt("invalid async frame completion index"));
        }
        self.optional_frame_value(id, 2 + operand_count + index)
    }

    /// Read one pending slot after the caller checks the count against its verified Await site.
    pub(crate) fn continuation_pending(
        &mut self,
        id: ContinuationId,
        index: u32,
    ) -> Result<PendingCompletion, StoreError> {
        if index >= MAX_PENDING {
            return Err(corrupt("invalid async pending completion index"));
        }
        let record = self.required_frame_record(
            pending_key(id, index),
            PENDING_PREFIX_BYTES + 1 + MAX_VALUE_BYTES,
        )?;
        if record.len() <= PENDING_PREFIX_BYTES {
            return Err(corrupt("truncated async pending completion"));
        }
        let region = u32_record(&record[..4])?;
        let target = u32_record(&record[5..PENDING_PREFIX_BYTES])?;
        let kind = match (record[4], target) {
            (0, NO_TARGET) => PendingKind::Normal,
            (1, NO_TARGET) => PendingKind::Return,
            (2, NO_TARGET) => PendingKind::Throw,
            (3, target) if target != NO_TARGET => PendingKind::Break(target),
            (4, target) if target != NO_TARGET => PendingKind::Continue(target),
            _ => return Err(corrupt("invalid async pending completion kind or target")),
        };
        let value = self.decode_optional_frame_value(&record[PENDING_PREFIX_BYTES..])?;
        let pending = PendingCompletion {
            region,
            kind,
            value,
        };
        pending.validate()?;
        Ok(pending)
    }

    /// Read and validate a loop point's fixed fields before processing its Values.
    pub(crate) fn continuation_for_of(
        &mut self,
        id: ContinuationId,
        index: u32,
        acquire_offset: u32,
    ) -> Result<EncodedLoop, StoreError> {
        if !self.script_profile().has_iterators() || index >= MAX_FOR_OF_LOOPS {
            return Err(corrupt("invalid async for-of slot"));
        }
        let record = self.required_frame_record(
            for_of_key(id, index),
            FOR_OF_PREFIX_BYTES + 2 * MAX_VALUE_BYTES,
        )?;
        Self::decode_open_iterator(record, acquire_offset)
    }

    pub(crate) fn continuation_object_literal(
        &mut self,
        id: ContinuationId,
        slot: u32,
    ) -> Result<SuspendedObjectLiteral, StoreError> {
        require_continuation_id(id)?;
        if !self.script_profile().has_object_rest_spread() || slot >= MAX_PENDING {
            return Err(corrupt("invalid continuation object literal slot"));
        }
        let record =
            self.required_frame_record(object_literal_key(id, slot), OBJECT_LITERAL_SLOT_BYTES)?;
        SuspendedObjectLiteral::decode(&record)
    }

    pub(crate) fn object_literal_owner(
        &mut self,
        target: ObjectId,
    ) -> Result<Option<ObjectLiteralOwner>, StoreError> {
        self.group
            .read_bounded(
                &object_literal_owner_key(target),
                OBJECT_LITERAL_OWNER_BYTES,
            )?
            .as_deref()
            .map(ObjectLiteralOwner::decode)
            .transpose()
    }

    pub(crate) fn continuation_spread(
        &mut self,
        id: ContinuationId,
        slot: u32,
    ) -> Result<SuspendedSpread, StoreError> {
        require_continuation_id(id)?;
        if !self.script_profile().has_spread() || slot >= MAX_PENDING {
            return Err(corrupt("invalid continuation spread slot"));
        }
        let record = self.required_frame_record(spread_key(id, slot), SPREAD_SLOT_BYTES)?;
        SuspendedSpread::decode(&record)
    }

    pub(crate) fn continuation_for_in(
        &mut self,
        id: ContinuationId,
        index: u32,
        acquire_offset: u32,
    ) -> Result<SuspendedForIn, StoreError> {
        if !self.script_profile().has_for_in() || index >= MAX_FOR_OF_LOOPS {
            return Err(corrupt("invalid async for-in slot"));
        }
        let record = self.required_frame_record(for_in_key(id, index), FOR_IN_SLOT_BYTES)?;
        let slot = SuspendedForIn::decode(&record)?;
        if slot.acquire_offset != acquire_offset {
            return Err(corrupt("invalid async for-in acquire offset"));
        }
        Ok(slot)
    }

    fn decode_open_iterator(
        record: Vec<u8>,
        acquire_offset: u32,
    ) -> Result<EncodedLoop, StoreError> {
        if record.len() < FOR_OF_PREFIX_BYTES
            || u32_record(&record[..4])? != acquire_offset
            || record[4] != 0
        {
            return Err(corrupt("invalid async for-of acquire offset or done bit"));
        }
        let iterator_len = u32_record(&record[5..FOR_OF_PREFIX_BYTES])? as usize;
        if !(1..=MAX_VALUE_BYTES).contains(&iterator_len) {
            return Err(corrupt("invalid async for-of iterator value length"));
        }
        let next_start = FOR_OF_PREFIX_BYTES + iterator_len;
        if record.len() <= next_start || record.len() - next_start > MAX_VALUE_BYTES {
            return Err(corrupt("invalid async for-of next value length"));
        }
        Ok(EncodedLoop { record, next_start })
    }

    /// A completed pattern owns no iterator or next-method edge.
    pub(crate) fn continuation_pattern(
        &mut self,
        id: ContinuationId,
        index: u32,
        offset: u32,
    ) -> Result<Option<EncodedLoop>, StoreError> {
        if !self.script_profile().has_patterns() || index >= MAX_PENDING {
            return Err(corrupt("invalid async pattern slot"));
        }
        let record = self.required_frame_record(
            pattern_key(id, index),
            FOR_OF_PREFIX_BYTES + 2 * MAX_VALUE_BYTES,
        )?;
        if let [offset_bytes @ .., 1] = record.as_slice() {
            if offset_bytes.len() == 4 && u32_record(offset_bytes)? == offset {
                return Ok(None);
            }
        }
        Self::decode_open_iterator(record, offset).map(Some)
    }

    pub(crate) fn continuation_reference(
        &mut self,
        id: ContinuationId,
        index: u32,
        offset: u32,
    ) -> Result<ReferenceBase, StoreError> {
        if !self.script_profile().has_patterns() || index >= MAX_PENDING {
            return Err(corrupt("invalid async binding reference slot"));
        }
        let record = self.required_frame_record(reference_key(id, index), 13)?;
        if record.get(..4) != Some(offset.to_be_bytes().as_slice()) {
            return Err(corrupt("invalid binding reference offset"));
        }
        match &record[4..] {
            [0, bytes @ ..] => ObjectId::read(bytes).map(ReferenceBase::Scope),
            [1] => Ok(ReferenceBase::Global),
            [2] => Ok(ReferenceBase::Unresolvable),
            _ => Err(corrupt("invalid binding reference record")),
        }
    }

    pub(crate) fn continuation_iterator_value(
        &mut self,
        encoded: &EncodedLoop,
    ) -> Result<Value, StoreError> {
        let iterator =
            self.required_frame_value(&encoded.record[FOR_OF_PREFIX_BYTES..encoded.next_start])?;
        if !matches!(iterator, Value::Object(_) | Value::Native(_)) {
            return Err(corrupt("async for-of iterator is not an object"));
        }
        Ok(iterator)
    }

    pub(crate) fn continuation_next_value(
        &mut self,
        encoded: &EncodedLoop,
    ) -> Result<Value, StoreError> {
        self.required_frame_value(&encoded.record[encoded.next_start..])
    }

    pub(crate) fn transfer_continuation_owner(
        &mut self,
        id: ContinuationId,
        awaited: PromiseId,
        reaction_index: u64,
        reaction: Reaction,
        queue_index: u64,
    ) -> Result<Change, StoreError> {
        let mut header = if matches!(
            self.group.checkpoint_format(),
            EXCEPTION_FORMAT
                | BINDINGS_FORMAT
                | ITERATORS_FORMAT
                | MAP_ITERATION_FORMAT
                | PROMISE_METHODS_FORMAT
                | STRING_ITERATORS_FORMAT
                | BINDING_PATTERNS_FORMAT
        ) {
            require_continuation_id(id)?;
            self.read_continuation_header(id)?
        } else {
            self.continuation_header(id)?
        };
        let branch = ReactionBranch {
            compartment: header.home,
            action: ReactionAction::Resume(id),
        };
        if reaction.on_fulfilled != branch
            || reaction.on_rejected != branch
            || header.awaited != awaited
            || header.owner != ResumeOwner::PendingReaction(reaction_index)
        {
            return Err(corrupt("mismatched async pending reaction and frame"));
        }
        header.owner = ResumeOwner::RunnableJob(queue_index);
        Ok(Change::Put(frame_key(id), header.encode()))
    }

    pub(crate) fn validate_continuation_job(
        &mut self,
        id: ContinuationId,
        header: SuspendedHeader,
        queue_index: u64,
        job_home: CompartmentId,
        completion: Completion,
    ) -> Result<ValidatedResume, StoreError> {
        require_continuation_id(id)?;
        if header.owner != ResumeOwner::RunnableJob(queue_index)
            || header.home != job_home
            || self.promise_state(header.awaited)? != PromiseState::Settled(completion)
        {
            return Err(corrupt("mismatched async runnable job and frame"));
        }
        Ok(ValidatedResume { id, header })
    }

    fn required_frame_record(
        &mut self,
        key: PointKey,
        max_bytes: usize,
    ) -> Result<Vec<u8>, StoreError> {
        self.group
            .read_bounded(&key, max_bytes)?
            .ok_or_else(|| corrupt("missing async frame record"))
    }

    fn required_frame_value(&mut self, bytes: &[u8]) -> Result<Value, StoreError> {
        if bytes.len() > MAX_VALUE_BYTES {
            return Err(corrupt("async frame value exceeds heap bounds"));
        }
        let value = decode_value_for_profile(bytes, self.script_profile())?;
        match value {
            Value::Object(id) => {
                self.kind(id)?;
            }
            Value::Native(Native::ByteOut { identity, .. }) => {
                if self.kind(identity)? != ObjectKind::Function {
                    return Err(corrupt("async frame endowment is not a function"));
                }
            }
            _ => {}
        }
        Ok(value)
    }

    fn optional_frame_value(
        &mut self,
        id: ContinuationId,
        index: u32,
    ) -> Result<Option<Value>, StoreError> {
        let record = self.required_frame_record(value_key(id, index), 1 + MAX_VALUE_BYTES)?;
        self.decode_optional_frame_value(&record)
    }

    fn decode_optional_frame_value(&mut self, record: &[u8]) -> Result<Option<Value>, StoreError> {
        match record {
            [0] => Ok(None),
            [1, bytes @ ..] => Ok(Some(self.required_frame_value(bytes)?)),
            _ => Err(corrupt("invalid async optional frame value")),
        }
    }
}

impl PendingCompletion {
    fn validate(&self) -> Result<(), StoreError> {
        if matches!(self.kind, PendingKind::Return | PendingKind::Throw) && self.value.is_none() {
            return Err(corrupt("async pending Return or Throw has no value"));
        }
        Ok(())
    }

    fn encode(&self) -> Result<Vec<u8>, StoreError> {
        self.validate()?;
        let (tag, target) = match self.kind {
            PendingKind::Normal => (0, NO_TARGET),
            PendingKind::Return => (1, NO_TARGET),
            PendingKind::Throw => (2, NO_TARGET),
            PendingKind::Break(target) if target != NO_TARGET => (3, target),
            PendingKind::Continue(target) if target != NO_TARGET => (4, target),
            _ => return Err(corrupt("invalid async pending completion target")),
        };
        let mut record = self.region.to_be_bytes().to_vec();
        record.push(tag);
        record.extend(target.to_be_bytes());
        match &self.value {
            Some(value) => {
                record.push(1);
                record.extend(encode_frame_value(value)?);
            }
            None => record.push(0),
        }
        Ok(record)
    }
}

impl SuspendedLoop {
    fn encode(&self) -> Result<Vec<u8>, StoreError> {
        if !matches!(self.iterator, Value::Object(_) | Value::Native(_)) {
            return Err(corrupt("async for-of iterator is not an object"));
        }
        let iterator = encode_frame_value(&self.iterator)?;
        let next = encode_frame_value(&self.next)?;
        let mut record = Vec::with_capacity(FOR_OF_PREFIX_BYTES + iterator.len() + next.len());
        record.extend(self.acquire_offset.to_be_bytes());
        record.push(0);
        record.extend((iterator.len() as u32).to_be_bytes());
        record.extend(iterator);
        record.extend(next);
        Ok(record)
    }
}

fn encode_frame_value(value: &Value) -> Result<Vec<u8>, StoreError> {
    let record = encode_value(value);
    if record.len() > MAX_VALUE_BYTES {
        return Err(corrupt("async frame value exceeds heap bounds"));
    }
    Ok(record)
}

fn value_change(
    id: ContinuationId,
    index: u32,
    value: &Value,
    optional: bool,
) -> Result<Change, StoreError> {
    let record = encode_frame_value(value)?;
    let record = if optional { tagged(1, record) } else { record };
    Ok(Change::Put(value_key(id, index), record))
}

fn optional_value_change(
    id: ContinuationId,
    index: u32,
    value: Option<&Value>,
) -> Result<Change, StoreError> {
    match value {
        Some(value) => value_change(id, index, value, true),
        None => Ok(Change::Put(value_key(id, index), vec![0])),
    }
}

fn require_continuation_id(id: ContinuationId) -> Result<(), StoreError> {
    nonzero_word(&id.0.to_be_bytes()).map(drop)
}

fn nonzero_word(bytes: &[u8]) -> Result<u64, StoreError> {
    let word = u64_record(bytes)?;
    if word == 0 {
        return Err(corrupt("zero async frame identity"));
    }
    Ok(word)
}

fn frame_point(space: Space, prefix: &[u8], id: ContinuationId) -> PointKey {
    PointKey {
        space,
        key: [prefix, &id.0.to_be_bytes()].concat(),
    }
}

fn slot_point(prefix: &[u8], id: ContinuationId, index: u32) -> PointKey {
    let mut point = frame_point(Space::Execution, prefix, id);
    point.key.extend(index.to_be_bytes());
    point
}

fn root_key(id: ContinuationId) -> PointKey {
    frame_point(Space::Root, b"script-async/", id)
}

fn frame_key(id: ContinuationId) -> PointKey {
    frame_point(Space::Execution, b"script-async-frame/", id)
}

pub(super) fn operand_key(id: ContinuationId, index: u32) -> PointKey {
    value_key(id, 2 + index)
}

fn value_key(id: ContinuationId, index: u32) -> PointKey {
    slot_point(b"script-async-value/", id, index)
}

fn scope_key(id: ContinuationId, index: u32) -> PointKey {
    slot_point(b"script-async-scope/", id, index)
}

fn pending_key(id: ContinuationId, index: u32) -> PointKey {
    slot_point(b"script-async-pending/", id, index)
}

fn pattern_key(id: ContinuationId, index: u32) -> PointKey {
    slot_point(b"script-async-binding-iterator/", id, index)
}

fn reference_key(id: ContinuationId, index: u32) -> PointKey {
    slot_point(b"script-async-binding-reference/", id, index)
}

pub(crate) fn object_literal_key(id: ContinuationId, slot: u32) -> PointKey {
    slot_point(b"script-async-object-literal/", id, slot)
}

pub(crate) fn object_literal_owner_key(target: ObjectId) -> PointKey {
    let mut key = b"script-object-literal-owner/".to_vec();
    key.extend(target.to_bytes());
    PointKey {
        space: Space::Execution,
        key,
    }
}

pub(crate) fn spread_key(id: ContinuationId, index: u32) -> PointKey {
    slot_point(b"script-async-spread/", id, index)
}

pub(crate) fn for_in_key(id: ContinuationId, index: u32) -> PointKey {
    slot_point(b"script-async-for-in/", id, index)
}

fn for_of_key(id: ContinuationId, index: u32) -> PointKey {
    slot_point(b"script-async-for-of/", id, index)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{MemoryStore, NextHead, Publication, Store, StoreErrorKind};
    use pigiron_promise_jobs::{JobQueue, Registration, ValueId};

    fn frame(callee: ObjectId, global: ObjectId, awaited: PromiseId) -> Suspended {
        Suspended {
            header: SuspendedHeader {
                artifact: [0xa5; 32],
                function: 2,
                await_offset: 0x1234,
                callee,
                home: CompartmentId(0),
                global,
                result: CapabilityId(8),
                awaited,
                owner: ResumeOwner::PendingReaction(0),
                scope_count: 2,
                operand_count: 1,
                saved_completion_count: 2,
                pending_count: None,
                loop_count: 0,
                for_in_count: 0,
                pattern_count: 0,
                reference_count: 0,
                spread_count: 0,
                literal_count: 0,
            },
            receiver: Value::Object(global),
            scopes: vec![Some(global), None],
            operands: vec![Value::Number(-0.0)],
            completion: None,
            saved_completions: vec![Some(Value::Undefined), Some(Value::Object(global))],
            pending: vec![],
            loops: vec![],
            for_in: vec![],
            spreads: vec![],
            object_literals: vec![],
            patterns: vec![],
            references: vec![],
        }
    }

    #[test]
    fn for_in_header_and_slot_have_exact_canonical_encodings() {
        let id = ContinuationId(1);
        let callee = ObjectId::from_bytes(3_u64.to_be_bytes());
        let global = ObjectId::from_bytes(4_u64.to_be_bytes());
        let mut frame = frame(callee, global, PromiseId(7));
        frame.header.pending_count = Some(0);
        frame.header.for_in_count = 1;
        frame.for_in.push(SuspendedForIn {
            acquire_offset: 0x1234,
            enumeration: 0x0102_0304_0506_0708,
        });
        let header = frame.header.encode();
        assert_eq!(header.len(), 121);
        assert_eq!(
            &header[105..],
            &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]
        );
        assert_eq!(SuspendedHeader::decode(&header).unwrap(), frame.header);
        let mut invalid = header;
        invalid[120] = 0;
        assert!(SuspendedHeader::decode(&invalid).is_err());

        let slot = [0, 0, 0x12, 0x34, 1, 2, 3, 4, 5, 6, 7, 8];
        let changes = frame.changes(id).unwrap();
        assert!(changes.contains(&Change::Put(for_in_key(id, 0), slot.to_vec())));
        let restored = SuspendedForIn::decode(&slot).unwrap();
        assert_eq!(restored.acquire_offset, 0x1234);
        assert_eq!(restored.enumeration, 0x0102_0304_0506_0708);
        assert!(SuspendedForIn::decode(&slot[..11]).is_err());
        assert!(SuspendedForIn::decode(&[0; 12]).is_err());
        assert!(frame
            .header
            .consume_changes(id)
            .contains(&Change::Delete(for_in_key(id, 0))));
    }

    #[test]
    fn async_header_and_slots_have_exact_canonical_encodings() {
        let id = ContinuationId(0x0102_0304_0506_0708);
        let callee = ObjectId::from_bytes(3_u64.to_be_bytes());
        let global = ObjectId::from_bytes(4_u64.to_be_bytes());
        let frame = frame(callee, global, PromiseId(7));
        let header = frame.header.encode();
        assert_eq!(header.len(), 101);
        assert_eq!(
            &header[32..],
            &[
                0, 0, 0, 2, 0, 0, 0x12, 0x34, // function and byte offset
                0, 0, 0, 0, 0, 0, 0, 3, // callee
                0, 0, 0, 0, 0, 0, 0, 0, // home
                0, 0, 0, 0, 0, 0, 0, 4, // global
                0, 0, 0, 0, 0, 0, 0, 8, // result
                0, 0, 0, 0, 0, 0, 0, 7, // awaited
                0, 0, 0, 0, 0, 0, 0, 0, 0, // owner and index
                0, 0, 0, 2, 0, 0, 0, 1, 0, 0, 0, 2, // counts
            ]
        );
        assert_eq!(SuspendedHeader::decode(&header).unwrap(), frame.header);

        let changes = frame.changes(id).unwrap();
        assert_eq!(
            changes[0],
            Change::Put(
                PointKey {
                    space: Space::Root,
                    key: b"script-async/\x01\x02\x03\x04\x05\x06\x07\x08".to_vec(),
                },
                vec![1],
            )
        );
        assert!(changes.contains(&Change::Put(value_key(id, 1), vec![0])));
        assert!(changes.contains(&Change::Put(
            value_key(id, 2),
            vec![4, 128, 0, 0, 0, 0, 0, 0, 0]
        )));
        assert!(changes.contains(&Change::Put(value_key(id, 3), vec![1, 0])));
        assert!(changes.contains(&Change::Put(scope_key(id, 1), vec![0])));
    }

    #[test]
    fn async_records_reject_malformed_headers_roots_and_slots() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        group.begin_delivery().unwrap();
        let mut heap = Heap::new(&mut group);
        let callee = heap.allocate(ObjectKind::Function).unwrap();
        let global = heap.allocate(ObjectKind::Ordinary).unwrap();
        let awaited = heap.allocate_promise().unwrap();
        let id = ContinuationId(heap.allocate_promise_identity().unwrap().unwrap());
        let frame = frame(callee, global, awaited);
        heap.stage(&frame.changes(id).unwrap()).unwrap();

        for offset in [0, 1, 100] {
            let mut truncated = frame.header.encode();
            truncated.truncate(offset);
            assert!(SuspendedHeader::decode(&truncated).is_err());
        }
        let mut trailing = frame.header.encode();
        trailing.push(0);
        assert!(SuspendedHeader::decode(&trailing).is_err());
        for (offset, byte) in [(35, 0), (71, 0), (80, 2), (89, 1), (93, 1), (97, 1)] {
            let mut malformed = frame.header.encode();
            malformed[offset] = byte;
            assert!(SuspendedHeader::decode(&malformed).is_err());
        }

        for bytes in [
            vec![0, 0],
            vec![1],
            vec![2],
            vec![1, 6, 0, 0, 0, 0, 0, 0, 0, 17],
        ] {
            heap.stage(&[Change::Put(value_key(id, 1), bytes)]).unwrap();
            assert_eq!(
                heap.continuation_completion(id).unwrap_err().kind,
                StoreErrorKind::Corrupt
            );
        }
        for bytes in [
            vec![0, 0],
            vec![1],
            vec![1, 0, 0, 0, 0, 0, 0, 0, 0],
            vec![2],
        ] {
            heap.stage(&[Change::Put(scope_key(id, 0), bytes)]).unwrap();
            assert_eq!(
                heap.continuation_scope(id, 0).unwrap_err().kind,
                StoreErrorKind::Corrupt
            );
        }
        heap.stage(&[Change::Put(root_key(id), vec![0])]).unwrap();
        assert_eq!(
            heap.continuation_header(id).unwrap_err().kind,
            StoreErrorKind::Corrupt
        );
        heap.stage(&[Change::Delete(root_key(id))]).unwrap();
        assert_eq!(
            heap.continuation_header(id).unwrap_err().kind,
            StoreErrorKind::Corrupt
        );
        heap.stage(&[Change::Put(value_key(id, 0), vec![0; MAX_VALUE_BYTES + 1])])
            .unwrap();
        assert_eq!(
            heap.continuation_receiver(id).unwrap_err().kind,
            StoreErrorKind::Corrupt
        );
    }

    #[test]
    fn protected_frame_records_require_canonical_counts_and_slots() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        group.enable_exception_format().unwrap();
        group.begin_delivery().unwrap();
        let mut heap = Heap::new(&mut group);
        let callee = heap.allocate(ObjectKind::Function).unwrap();
        let global = heap.allocate(ObjectKind::Ordinary).unwrap();
        let awaited = heap.allocate_promise().unwrap();
        let id = ContinuationId(0x0102_0304_0506_0708);
        let mut frame = frame(callee, global, awaited);
        heap.stage(&frame.changes(id).unwrap()).unwrap();
        assert!(heap.continuation_header(id).is_err());

        frame.header.pending_count = Some(1);
        assert!(frame.changes(id).is_err());
        frame.pending.push(PendingCompletion {
            region: 0x01020304,
            kind: PendingKind::Continue(0x05060708),
            value: Some(Value::Undefined),
        });
        let changes = frame.changes(id).unwrap();
        let canonical = vec![1, 2, 3, 4, 4, 5, 6, 7, 8, 1, 0];
        assert_eq!(
            changes.last().unwrap(),
            &Change::Put(
                PointKey {
                    space: Space::Execution,
                    key: b"script-async-pending/\x01\x02\x03\x04\x05\x06\x07\x08\0\0\0\0".to_vec(),
                },
                canonical.clone(),
            )
        );
        assert_eq!(&frame.header.encode()[HEADER_BYTES..], &[0, 0, 0, 1]);
        heap.stage(&changes).unwrap();
        assert_eq!(heap.continuation_header(id).unwrap(), frame.header);
        assert_eq!(heap.continuation_pending(id, 0).unwrap(), frame.pending[0]);

        let mut invalid_header = frame.header.encode();
        invalid_header[HEADER_BYTES..].copy_from_slice(&(MAX_PENDING + 1).to_be_bytes());
        heap.stage(&[Change::Put(frame_key(id), invalid_header)])
            .unwrap();
        assert!(heap.continuation_header(id).is_err());

        for malformed in [
            canonical[..PENDING_PREFIX_BYTES].to_vec(),
            vec![1, 2, 3, 4, 5, 255, 255, 255, 255, 0], // unknown kind
            vec![1, 2, 3, 4, 0, 5, 6, 7, 8, 0],         // normal with a target
            vec![1, 2, 3, 4, 3, 255, 255, 255, 255, 0], // break without a target
            vec![1, 2, 3, 4, 1, 255, 255, 255, 255, 0], // empty return
            vec![1, 2, 3, 4, 2, 255, 255, 255, 255, 0], // empty throw
            vec![1, 2, 3, 4, 4, 5, 6, 7, 8, 2],         // unknown optional tag
            vec![1, 2, 3, 4, 4, 5, 6, 7, 8, 1, 0, 0],   // noncanonical value
            vec![0; PENDING_PREFIX_BYTES + 2 + MAX_VALUE_BYTES], // oversized
        ] {
            heap.stage(&[Change::Put(pending_key(id, 0), malformed)])
                .unwrap();
            assert_eq!(
                heap.continuation_pending(id, 0).unwrap_err().kind,
                StoreErrorKind::Corrupt
            );
        }
        assert_eq!(
            heap.continuation_pending(id, MAX_PENDING).unwrap_err().kind,
            StoreErrorKind::Corrupt
        );
    }

    #[test]
    fn for_of_records_require_canonical_header_and_open_object_iterator() {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        group.enable_iterators_format().unwrap();
        group.begin_delivery().unwrap();
        let mut heap = Heap::new(&mut group);
        let callee = heap.allocate(ObjectKind::Function).unwrap();
        let global = heap.allocate(ObjectKind::Ordinary).unwrap();
        let awaited = heap.allocate_promise().unwrap();
        let id = ContinuationId(0x0102_0304_0506_0708);
        let mut frame = frame(callee, global, awaited);

        frame.header.pending_count = Some(0);
        assert_eq!(frame.header.encode().len(), PROTECTED_HEADER_BYTES);
        heap.stage(&frame.changes(id).unwrap()).unwrap();
        assert_eq!(heap.continuation_header(id).unwrap(), frame.header);

        frame.header.loop_count = 1;
        let acquire = 0x01020304;
        let iterator = Value::Native(Native::Map);
        let next = Value::Undefined; // Acquisition does not require a callable next.
        frame.loops.push(SuspendedLoop {
            acquire_offset: acquire,
            iterator: iterator.clone(),
            next: next.clone(),
        });
        let header = frame.header.encode();
        assert_eq!(header.len(), ITERATOR_HEADER_BYTES);
        assert_eq!(&header[PROTECTED_HEADER_BYTES..], &[0, 0, 0, 1]);
        let changes = frame.changes(id).unwrap();
        let canonical = vec![1, 2, 3, 4, 0, 0, 0, 0, 2, 7, 1, 0];
        assert_eq!(
            changes.last().unwrap(),
            &Change::Put(
                PointKey {
                    space: Space::Execution,
                    key: b"script-async-for-of/\x01\x02\x03\x04\x05\x06\x07\x08\0\0\0\0".to_vec(),
                },
                canonical.clone(),
            )
        );
        heap.stage(&changes).unwrap();
        assert_eq!(heap.continuation_header(id).unwrap(), frame.header);
        let slot = heap.continuation_for_of(id, 0, acquire).unwrap();
        assert_eq!(heap.continuation_iterator_value(&slot).unwrap(), iterator);
        assert_eq!(heap.continuation_next_value(&slot).unwrap(), next);
        assert!(heap.continuation_for_of(id, 0, acquire + 1).is_err());
        assert!(heap.continuation_for_of(id, 1, acquire).is_err());

        for count in [0, MAX_FOR_OF_LOOPS + 1] {
            let mut invalid = header.clone();
            invalid[PROTECTED_HEADER_BYTES..].copy_from_slice(&count.to_be_bytes());
            heap.stage(&[Change::Put(frame_key(id), invalid)]).unwrap();
            assert!(heap.continuation_header(id).is_err());
        }
        for invalid in [
            canonical[..9].to_vec(),
            vec![1, 2, 3, 4, 1, 0, 0, 0, 2, 7, 1, 0], // done
            vec![1, 2, 3, 4, 0, 0, 0, 0, 0, 7, 1, 0], // empty iterator value
        ] {
            heap.stage(&[Change::Put(for_of_key(id, 0), invalid)])
                .unwrap();
            assert!(heap.continuation_for_of(id, 0, acquire).is_err());
        }
        for invalid in [
            vec![1, 2, 3, 4, 0, 0, 0, 0, 1, 0, 0], // primitive iterator
            vec![1, 2, 3, 4, 0, 0, 0, 0, 9, 6, 0, 0, 0, 0, 0, 0, 0, 99, 0], // missing object
        ] {
            heap.stage(&[Change::Put(for_of_key(id, 0), invalid)])
                .unwrap();
            let slot = heap.continuation_for_of(id, 0, acquire).unwrap();
            assert!(heap.continuation_iterator_value(&slot).is_err());
        }
        let mut trailing = canonical;
        trailing.push(0);
        heap.stage(&[Change::Put(for_of_key(id, 0), trailing)])
            .unwrap();
        let slot = heap.continuation_for_of(id, 0, acquire).unwrap();
        assert!(heap.continuation_next_value(&slot).is_err());

        heap.stage(&[Change::Put(
            for_of_key(id, 0),
            vec![0; FOR_OF_PREFIX_BYTES + 2 * MAX_VALUE_BYTES + 1],
        )])
        .unwrap();
        assert!(heap.continuation_for_of(id, 0, acquire).is_err());

        let legacy_store = MemoryStore::new();
        let mut legacy_group = legacy_store.begin(None).unwrap();
        legacy_group.enable_exception_format().unwrap();
        legacy_group.begin_delivery().unwrap();
        let mut legacy_heap = Heap::new(&mut legacy_group);
        legacy_heap.stage(&changes).unwrap();
        assert!(legacy_heap.continuation_for_of(id, 0, acquire).is_err());
        assert!(legacy_heap.continuation_header(id).is_err());
    }

    #[test]
    fn async_frame_consumption_is_atomic_after_cold_reopen_and_queue_wrap() {
        frame_consumption_is_atomic_after_cold_reopen_and_queue_wrap(false);
    }

    #[test]
    fn protected_frame_consumption_is_atomic_after_cold_reopen_and_queue_wrap() {
        frame_consumption_is_atomic_after_cold_reopen_and_queue_wrap(true);
    }

    fn frame_consumption_is_atomic_after_cold_reopen_and_queue_wrap(protected: bool) {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        let format = if protected {
            group.enable_exception_format().unwrap();
            EXCEPTION_FORMAT
        } else {
            group.enable_async_format().unwrap();
            crate::store::ASYNC_FORMAT
        };
        Heap::for_initialization(&mut group)
            .initialize_promise_queue()
            .unwrap();
        group.begin_delivery().unwrap();
        let mut heap = Heap::new(&mut group);
        let callee = heap.allocate(ObjectKind::Function).unwrap();
        let global = heap.allocate(ObjectKind::Ordinary).unwrap();
        let awaited = heap.allocate_promise().unwrap();
        let id = ContinuationId(heap.allocate_promise_identity().unwrap().unwrap());
        let mut frame = frame(callee, global, awaited);
        if protected {
            let retained = heap.allocate(ObjectKind::Ordinary).unwrap();
            frame.pending = vec![
                PendingCompletion {
                    region: 0,
                    kind: PendingKind::Normal,
                    value: None,
                },
                PendingCompletion {
                    region: 3,
                    kind: PendingKind::Return,
                    value: Some(Value::Undefined),
                },
                PendingCompletion {
                    region: 5,
                    kind: PendingKind::Throw,
                    value: Some(Value::Object(retained)),
                },
                PendingCompletion {
                    region: 7,
                    kind: PendingKind::Break(4),
                    value: Some(Value::from("result")),
                },
                PendingCompletion {
                    region: 9,
                    kind: PendingKind::Continue(6),
                    value: None,
                },
            ];
            frame.header.pending_count = Some(5);
        }
        let branch = ReactionBranch {
            compartment: frame.header.home,
            action: ReactionAction::Resume(id),
        };
        let reaction = Reaction {
            on_fulfilled: branch,
            on_rejected: branch,
        };
        let mut state = heap.promise_state(awaited).unwrap();
        let Registration::Retain { index, reaction } = state.register(reaction, None).unwrap()
        else {
            panic!("awaited Promise must be pending");
        };
        heap.retain_promise_reaction_with(
            awaited,
            state,
            index,
            reaction,
            &frame.changes(id).unwrap(),
        )
        .unwrap();
        group.finish_delivery().unwrap();
        let next = NextHead {
            revision: "suspended".into(),
            format_version: format.into(),
            consumer: vec![],
        };
        assert!(matches!(group.commit(next, &[]), Publication::Committed(_)));

        let mut group = store.begin(Some("suspended")).unwrap();
        let dispatch = |heap: &mut Heap<'_, _>| {
            let header = heap.continuation_header(id).unwrap();
            assert_eq!(header, frame.header);
            assert_eq!(heap.continuation_receiver(id).unwrap(), frame.receiver);
            assert_eq!(heap.continuation_scope(id, 0).unwrap(), Some(global));
            assert_eq!(heap.continuation_scope(id, 1).unwrap(), None);
            let Value::Number(operand) = heap.continuation_operand(id, 0).unwrap() else {
                panic!("expected Number");
            };
            assert_eq!(operand.to_bits(), (-0.0_f64).to_bits());
            assert_eq!(heap.continuation_completion(id).unwrap(), None);
            assert_eq!(
                heap.continuation_saved_completion(id, 1, 0).unwrap(),
                Some(Value::Undefined)
            );
            assert_eq!(
                heap.continuation_saved_completion(id, 1, 1).unwrap(),
                Some(Value::Object(global))
            );
            for (index, pending) in (0..).zip(&frame.pending) {
                assert_eq!(&heap.continuation_pending(id, index).unwrap(), pending);
            }

            let mut state = heap.promise_state(awaited).unwrap();
            let value = Value::Object(global);
            heap.write_promise_value(ValueId(2), &value).unwrap();
            heap.write_promise_value(ValueId(3), &value).unwrap();
            let completion = Completion::Fulfill(ValueId(2));
            let mut fanout = state.settle(completion, None).unwrap();
            heap.write_promise_state(awaited, state).unwrap();
            let index = fanout.next_index().unwrap();
            let reaction = heap.promise_reaction(awaited, index).unwrap();
            let job = fanout.schedule_next(reaction).unwrap();
            let mut queue = JobQueue {
                head: u64::MAX,
                count: 0,
            };
            let queued = queue.enqueue(job).unwrap();
            assert_eq!(queued.index, u64::MAX);
            let wrong_branch = ReactionBranch {
                compartment: CompartmentId(7),
                ..branch
            };
            let mismatched = Reaction {
                on_rejected: wrong_branch,
                ..reaction
            };
            assert!(heap
                .transfer_continuation_owner(id, awaited, index, mismatched, queued.index)
                .is_err());
            assert!(heap
                .transfer_continuation_owner(id, awaited, index + 1, reaction, queued.index)
                .is_err());
            assert!(heap
                .transfer_continuation_owner(
                    id,
                    PromiseId(awaited.0 + 1),
                    index,
                    reaction,
                    queued.index
                )
                .is_err());
            let change = heap
                .transfer_continuation_owner(id, awaited, index, reaction, queued.index)
                .unwrap();
            heap.stage_promise_enqueue_with(queue, queued, Some((awaited, index)), &[change])
                .unwrap();
            assert!(heap.promise_reaction(awaited, index).is_err());

            let mut queue = heap.promise_queue().unwrap();
            let index = queue.pop_index().unwrap();
            assert_eq!(index, u64::MAX);
            assert_eq!(queue.head, 0);
            assert_eq!(heap.peek_promise_job(index).unwrap(), job);
            let header = heap.continuation_header(id).unwrap();
            assert!(heap
                .validate_continuation_job(id, header, 0, job.compartment, completion)
                .is_err());
            assert!(heap
                .validate_continuation_job(id, header, index, wrong_branch.compartment, completion)
                .is_err());
            assert!(heap
                .validate_continuation_job(
                    id,
                    header,
                    index,
                    job.compartment,
                    Completion::Reject(ValueId(2))
                )
                .is_err());
            assert!(heap
                .validate_continuation_job(
                    id,
                    header,
                    index,
                    job.compartment,
                    Completion::Fulfill(ValueId(3))
                )
                .is_err());
            let validated = heap
                .validate_continuation_job(id, header, index, job.compartment, completion)
                .unwrap();
            heap.pop_promise_job_with(queue, index, &validated.consume_changes())
                .unwrap();
            assert!(heap.peek_promise_job(index).is_err());
            assert!(heap.continuation_header(id).is_err());
            assert!(heap.continuation_receiver(id).is_err());
            assert!(heap.continuation_scope(id, 0).is_err());
            for (index, _) in (0..).zip(&frame.pending) {
                assert!(heap.continuation_pending(id, index).is_err());
            }
        };

        group.begin_delivery().unwrap();
        dispatch(&mut Heap::new(&mut group));
        group.discard_delivery().unwrap();
        group.begin_delivery().unwrap();
        dispatch(&mut Heap::new(&mut group));
        group.finish_delivery().unwrap();
        let next = NextHead {
            revision: "resumed".into(),
            format_version: format.into(),
            consumer: vec![],
        };
        assert!(matches!(group.commit(next, &[]), Publication::Committed(_)));
        let mut group = store.begin(Some("resumed")).unwrap();
        let mut heap = Heap::new(&mut group);
        assert!(heap.continuation_header(id).is_err());
        for (index, _) in (0..).zip(&frame.pending) {
            assert!(heap.continuation_pending(id, index).is_err());
        }
    }
}
