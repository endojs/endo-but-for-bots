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
        RawSuperBase | SuperClassSnapshot => {
            matches!(value, Value::Object(_) | Value::Native(_) | Value::Null)
        }
        CanonicalSuperBase | DerivedSuperReceiver | PrivateLogicalReceiver => {
            matches!(value, Value::Object(_) | Value::Native(_))
        }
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
pub(crate) const FOR_OF_PREFIX_BYTES: usize = 9;
pub(crate) const MAX_FOR_OF_LOOPS: u32 = 256;
pub(crate) const PENDING_PREFIX_BYTES: usize = 9;
const MAX_SCOPES: u32 = 256 + 1 + 256;
const MAX_OPERANDS: u32 = 1_024;
const MAX_COMPLETIONS: u32 = 1_024;
const MAX_PENDING: u32 = 256;
const NO_TARGET: u32 = u32::MAX;
pub(crate) const ASYNC_CLOSE_BIT: u32 = 1 << 31;
pub(crate) const ASYNC_CLOSE_PREFIX: &[u8] = b"script-async-iterator-close/";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SuspensionId {
    Async(ContinuationId),
    Generator(ObjectId),
    AsyncGenerator(ContinuationId),
}

impl From<ContinuationId> for SuspensionId {
    fn from(id: ContinuationId) -> Self {
        Self::Async(id)
    }
}

impl SuspensionId {
    pub(crate) fn word(self) -> u64 {
        match self {
            Self::Async(id) | Self::AsyncGenerator(id) => id.0,
            Self::Generator(id) => u64::from_be_bytes(id.to_bytes()),
        }
    }

    pub(crate) fn is_generator(self) -> bool {
        matches!(self, Self::Generator(_) | Self::AsyncGenerator(_))
    }

    pub(crate) fn supports_script_lexical_reference(
        self,
        profile: crate::compiler::ScriptProfile,
    ) -> bool {
        matches!(self, Self::AsyncGenerator(_)) || profile.supports_assignment_patterns()
    }

    pub(crate) fn literal_owner(self, slot: u32) -> Vec<u8> {
        match self {
            Self::AsyncGenerator(id) => {
                [b"\x02".as_slice(), &id.0.to_be_bytes(), &slot.to_be_bytes()].concat()
            }
            Self::Async(frame) => ObjectLiteralOwner { frame, slot }.encode(),
            Self::Generator(id) => {
                [b"\x01".as_slice(), &id.to_bytes(), &slot.to_be_bytes()].concat()
            }
        }
    }
}

pub(crate) const GENERATOR_HEADER_BYTES: usize = 100;

#[derive(Clone, Copy, Debug)]
pub(crate) struct GeneratorHeader {
    pub artifact: [u8; 32],
    pub function: u32,
    pub offset: u32,
    pub callee: ObjectId,
    pub home: CompartmentId,
    pub global: ObjectId,
    pub counts: [u32; 9],
    pub class_count: Option<u32>,
}

/// The additional count follows the canonical predecessor header and is selected
/// by the checkpoint lineage. Several valid async header lengths overlap.
fn separate_class_count(bytes: &[u8], classes: bool) -> Result<(&[u8], Option<u32>), StoreError> {
    if !classes {
        return Ok((bytes, None));
    }
    let (prefix, count) = bytes
        .split_last_chunk::<4>()
        .ok_or_else(|| corrupt("missing frame class count"))?;
    let count = u32_record(count)?;
    if count > MAX_PENDING {
        return Err(corrupt("excessive frame class count"));
    }
    Ok((prefix, Some(count)))
}

impl GeneratorHeader {
    pub(crate) fn decode(bytes: &[u8], classes: bool) -> Result<Self, StoreError> {
        let (bytes, class_count) = separate_class_count(bytes, classes)?;
        if bytes.len() != GENERATOR_HEADER_BYTES {
            return Err(corrupt("invalid generator frame header length"));
        }
        let mut counts = [0; 9];
        for (count, encoded) in counts.iter_mut().zip(bytes[64..].chunks_exact(4)) {
            *count = u32_record(encoded)?;
        }
        let [scopes, values, pending, loops, for_in, patterns, references, spreads, literals] =
            counts;
        let function = u32_record(&bytes[32..36])?;
        if function == 0
            || !(1..=MAX_SCOPES).contains(&scopes)
            || !(2..=2 + MAX_OPERANDS + MAX_COMPLETIONS).contains(&values)
            || references > MAX_PENDING
            || [pending, loops, for_in, patterns, spreads, literals]
                .iter()
                .any(|&count| count > MAX_PENDING)
            || pending + loops + for_in + patterns + spreads + literals + class_count.unwrap_or(0)
                > MAX_PENDING
        {
            return Err(corrupt("invalid generator frame counts"));
        }
        Ok(Self {
            artifact: bytes[..32].try_into().expect("artifact address range"),
            function,
            offset: u32_record(&bytes[36..40])?,
            callee: ObjectId::read(&bytes[40..48])?,
            home: CompartmentId(u64_record(&bytes[48..56])?),
            global: ObjectId::read(&bytes[56..64])?,
            counts,
            class_count,
        })
    }

    pub(crate) fn layout(
        self,
        operand_count: usize,
        saved_completion_count: usize,
    ) -> Result<FrameLayout, StoreError> {
        let [scope_count, values, pending, loop_count, for_in_count, pattern_count, reference_count, spread_count, literal_count] =
            self.counts;
        if operand_count > MAX_OPERANDS as usize
            || saved_completion_count > MAX_COMPLETIONS as usize
            || values as usize != 2 + operand_count + saved_completion_count
            || literal_count as usize > operand_count
        {
            return Err(corrupt("invalid generator frame value layout"));
        }
        Ok(FrameLayout {
            artifact: self.artifact,
            function: self.function,
            offset: self.offset,
            callee: self.callee,
            home: self.home,
            global: self.global,
            scope_count,
            operand_count: operand_count as u32,
            saved_completion_count: saved_completion_count as u32,
            pending_count: Some(pending),
            loop_count,
            for_in_count,
            pattern_count,
            reference_count,
            spread_count,
            literal_count,
            class_count: self.class_count,
        })
    }

    pub(super) fn encode(header: FrameLayout) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(GENERATOR_HEADER_BYTES);
        bytes.extend(header.artifact);
        bytes.extend(header.function.to_be_bytes());
        bytes.extend(header.offset.to_be_bytes());
        bytes.extend(header.callee.to_bytes());
        bytes.extend(header.home.0.to_be_bytes());
        bytes.extend(header.global.to_bytes());
        for count in header.slot_counts().into_iter().chain(header.class_count) {
            bytes.extend(count.to_be_bytes());
        }
        bytes
    }
}

pub(super) const GENERATOR_TABLES: [&[u8]; 9] = [
    b"scope/",
    b"value/",
    b"pending/",
    b"for-of/",
    b"for-in/",
    b"binding-iterator/",
    b"binding-reference/",
    b"spread/",
    b"object-literal/",
];

pub(crate) fn generator_key(suffix: &[u8], id: ObjectId, slot: Option<u32>) -> PointKey {
    let mut key = [b"script-generator-".as_slice(), suffix, &id.to_bytes()].concat();
    if let Some(slot) = slot {
        key.extend(slot.to_be_bytes());
    }
    PointKey {
        space: Space::Execution,
        key,
    }
}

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
    /// Present in every profile 32 frame, even with no active class.
    pub class_count: Option<u32>,
}

/// Closure authority and indexed dimensions shared by the two suspension formats.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FrameLayout {
    pub artifact: [u8; 32],
    pub function: u32,
    pub offset: u32,
    pub callee: ObjectId,
    pub home: CompartmentId,
    pub global: ObjectId,
    pub scope_count: u32,
    pub operand_count: u32,
    pub saved_completion_count: u32,
    pub pending_count: Option<u32>,
    pub loop_count: u32,
    pub for_in_count: u32,
    pub pattern_count: u32,
    pub reference_count: u32,
    pub spread_count: u32,
    pub literal_count: u32,
    /// Present in every profile 32 frame, even with no active class.
    pub class_count: Option<u32>,
}

impl From<SuspendedHeader> for FrameLayout {
    fn from(header: SuspendedHeader) -> Self {
        Self {
            artifact: header.artifact,
            function: header.function,
            offset: header.await_offset,
            callee: header.callee,
            home: header.home,
            global: header.global,
            scope_count: header.scope_count,
            operand_count: header.operand_count,
            saved_completion_count: header.saved_completion_count,
            pending_count: header.pending_count,
            loop_count: header.loop_count,
            for_in_count: header.for_in_count,
            pattern_count: header.pattern_count,
            reference_count: header.reference_count,
            spread_count: header.spread_count,
            literal_count: header.literal_count,
            class_count: header.class_count,
        }
    }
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
    pub adapted: bool,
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
    ScriptLexical,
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
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct SuspendedReference {
    pub resolve_offset: u32,
    pub base: ReferenceBase,
}

pub(crate) struct EncodedLoop {
    pub(crate) adapted: bool,
    canonical: bool,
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

pub(crate) struct Suspended<H> {
    pub header: H,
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

impl FrameLayout {
    fn slot_counts(self) -> [u32; 9] {
        [
            self.scope_count,
            2 + self.operand_count + self.saved_completion_count,
            self.pending_count.unwrap_or(0),
            self.loop_count,
            self.for_in_count,
            self.pattern_count,
            self.reference_count,
            self.spread_count,
            self.literal_count,
        ]
    }

    pub(crate) fn consume_generator(self, id: ObjectId, delegate: bool) -> Vec<Change> {
        self.consume_generator_slots(SuspensionId::Generator(id), delegate)
    }

    pub(crate) fn consume_generator_slots(self, id: SuspensionId, delegate: bool) -> Vec<Change> {
        let mut changes = vec![Change::Delete(generator_point(b"frame/", id, None))];
        for (table, count) in GENERATOR_TABLES.into_iter().zip(self.slot_counts()) {
            changes.extend(
                (0..count).map(|slot| Change::Delete(generator_point(table, id, Some(slot)))),
            );
        }
        if delegate {
            changes.push(Change::Delete(generator_point(b"delegate/", id, None)));
        }
        changes
    }
}

pub(super) fn async_header_size(profile: crate::compiler::ScriptProfile) -> usize {
    if profile.has_object_rest_spread() {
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
    }
}

pub(super) fn decode_async_header(
    record: &[u8],
    profile: crate::compiler::ScriptProfile,
) -> Result<SuspendedHeader, StoreError> {
    let classes = profile.supports_base_classes();
    let size = async_header_size(profile);
    let (prefix, _) = separate_class_count(record, classes)?;
    if prefix.len() != size
        && !(size >= ITERATOR_HEADER_BYTES && prefix.len() == PROTECTED_HEADER_BYTES)
        && !(size >= PATTERN_HEADER_BYTES && prefix.len() == ITERATOR_HEADER_BYTES)
        && !(size >= FOR_IN_HEADER_BYTES && prefix.len() == PATTERN_HEADER_BYTES)
        && !(size >= SPREAD_HEADER_BYTES && prefix.len() == FOR_IN_HEADER_BYTES)
        && !(size == OBJECT_LITERAL_HEADER_BYTES && prefix.len() == SPREAD_HEADER_BYTES)
    {
        return Err(corrupt(
            "async frame header does not match checkpoint format",
        ));
    }
    SuspendedHeader::decode(record, classes)
}

impl SuspendedHeader {
    fn from_frame(
        frame: FrameLayout,
        result: CapabilityId,
        awaited: PromiseId,
        owner: ResumeOwner,
    ) -> Self {
        Self {
            result,
            awaited,
            owner,
            artifact: frame.artifact,
            function: frame.function,
            await_offset: frame.offset,
            callee: frame.callee,
            home: frame.home,
            global: frame.global,
            scope_count: frame.scope_count,
            operand_count: frame.operand_count,
            saved_completion_count: frame.saved_completion_count,
            pending_count: frame.pending_count,
            loop_count: frame.loop_count,
            for_in_count: frame.for_in_count,
            pattern_count: frame.pattern_count,
            reference_count: frame.reference_count,
            spread_count: frame.spread_count,
            literal_count: frame.literal_count,
            class_count: frame.class_count,
        }
    }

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
        if let Some(count) = self.class_count {
            record.extend(count.to_be_bytes());
        }
        record
    }

    pub(crate) fn decode(bytes: &[u8], classes: bool) -> Result<Self, StoreError> {
        let (bytes, class_count) = separate_class_count(bytes, classes)?;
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
        if !protected && (classes || bytes.len() != HEADER_BYTES) {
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
            class_count,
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
                        + class_count.unwrap_or(0)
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

#[cfg(test)]
impl Suspended<SuspendedHeader> {
    fn changes(&self, id: ContinuationId) -> Result<Vec<Change>, StoreError> {
        let header = self.header.encode();
        SuspendedHeader::decode(&header, self.header.class_count.is_some())?;
        self.frame_changes(id.into(), self.header.into(), header)
    }
}

impl Suspended<FrameLayout> {
    pub(crate) fn async_changes(
        &self,
        id: ContinuationId,
        result: CapabilityId,
        awaited: PromiseId,
        owner: ResumeOwner,
    ) -> Result<Vec<Change>, StoreError> {
        let header = SuspendedHeader::from_frame(self.header, result, awaited, owner).encode();
        SuspendedHeader::decode(&header, self.header.class_count.is_some())?;
        self.frame_changes(id.into(), self.header, header)
    }

    pub(crate) fn async_generator_changes(
        &self,
        id: ContinuationId,
        generator: ObjectId,
        head: u64,
        mode: crate::compiler::AsyncGeneratorMode,
    ) -> Result<Vec<Change>, StoreError> {
        let bytes =
            super::async_generators::FrameHeader::encode(generator, head, mode, self.header);
        super::async_generators::FrameHeader::decode(&bytes)?
            .layout
            .layout(self.operands.len(), self.saved_completions.len())?;
        self.frame_changes(SuspensionId::AsyncGenerator(id), self.header, bytes)
    }

    pub(crate) fn generator_changes(&self, id: ObjectId) -> Result<Vec<Change>, StoreError> {
        let header = GeneratorHeader::encode(self.header);
        GeneratorHeader::decode(&header, self.header.class_count.is_some())?
            .layout(self.operands.len(), self.saved_completions.len())?;
        self.frame_changes(SuspensionId::Generator(id), self.header, header)
    }
}

impl<H> Suspended<H> {
    fn frame_changes(
        &self,
        id: SuspensionId,
        layout: FrameLayout,
        header: Vec<u8>,
    ) -> Result<Vec<Change>, StoreError> {
        nonzero_word(&id.word().to_be_bytes())?;
        if self.scopes.len() != layout.scope_count as usize
            || self.operands.len() != layout.operand_count as usize
            || self.saved_completions.len() != layout.saved_completion_count as usize
            || self.pending.len() != layout.pending_count.unwrap_or(0) as usize
            || self.for_in.len() != layout.for_in_count as usize
            || self.loops.len() != layout.loop_count as usize
            || self.patterns.len() != layout.pattern_count as usize
            || self.references.len() != layout.reference_count as usize
            || self.spreads.len() != layout.spread_count as usize
            || self.object_literals.len() != layout.literal_count as usize
            || ((layout.for_in_count != 0
                || layout.loop_count != 0
                || layout.pattern_count != 0
                || layout.reference_count != 0
                || layout.spread_count != 0
                || layout.literal_count != 0)
                && layout.pending_count.is_none())
        {
            return Err(corrupt("frame slot counts differ from header"));
        }
        let mut changes = match id {
            SuspensionId::Async(id) => vec![
                Change::Put(root_key(id), vec![1]),
                Change::Put(frame_key(id), header),
                value_change(id.into(), 0, &self.receiver, false)?,
            ],
            id => vec![Change::Put(generator_point(b"frame/", id, None), header)],
        };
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
        if id.is_generator() {
            changes.push(value_change(id, 0, &self.receiver, false)?);
            changes.push(optional_value_change(id, 1, self.completion.as_ref())?);
        }
        for (index, operand) in (2..).zip(&self.operands) {
            changes.push(value_change(id, index, operand, false)?);
        }
        if !id.is_generator() {
            changes.push(optional_value_change(id, 1, self.completion.as_ref())?);
        }
        for (index, completion) in (2 + layout.operand_count..).zip(&self.saved_completions) {
            changes.push(optional_value_change(id, index, completion.as_ref())?);
        }
        for (index, pending) in (0..).zip(&self.pending) {
            changes.push(Change::Put(pending_key(id, index), pending.encode()?));
        }
        for (index, live) in (0..).zip(&self.loops) {
            changes.push(Change::Put(for_of_key(id, index), live.encode()?));
        }
        if id.is_generator() {
            for (index, live) in (0..).zip(&self.for_in) {
                changes.push(Change::Put(for_in_key(id, index), live.encode()?));
            }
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
                ReferenceBase::ScriptLexical => bytes.push(3),
            }
            changes.push(Change::Put(reference_key(id, index), bytes));
        }
        for (index, slot) in (0..).zip(&self.spreads) {
            changes.push(Change::Put(spread_key(id, index), slot.encode()?));
        }
        if !id.is_generator() {
            for (index, live) in (0..).zip(&self.for_in) {
                changes.push(Change::Put(for_in_key(id, index), live.encode()?));
            }
        }
        for (slot, literal) in (0..).zip(&self.object_literals) {
            changes.push(Change::Put(object_literal_key(id, slot), literal.encode()));
            changes.push(Change::Put(
                object_literal_owner_key(literal.target),
                id.literal_owner(slot),
            ));
        }
        Ok(changes)
    }
}

impl<G: StoreGroup> Heap<'_, G> {
    pub(crate) fn generator_header(&mut self, id: ObjectId) -> Result<GeneratorHeader, StoreError> {
        if !self.script_profile().supports_generators() {
            return Err(corrupt("generator frame requires profile 28"));
        }
        let classes = self.script_profile().supports_base_classes();
        GeneratorHeader::decode(
            &self.required_frame_record(
                generator_key(b"frame/", id, None),
                GENERATOR_HEADER_BYTES + 4 * usize::from(classes),
            )?,
            classes,
        )
    }

    pub(crate) fn generator_delegate(
        &mut self,
        id: ObjectId,
    ) -> Result<(Value, Value), StoreError> {
        let point = self.required_frame_record(
            generator_key(b"delegate/", id, None),
            4 + 2 * MAX_VALUE_BYTES,
        )?;
        self.decode_generator_delegate(&point)
    }

    pub(crate) fn decode_generator_delegate(
        &mut self,
        point: &[u8],
    ) -> Result<(Value, Value), StoreError> {
        let (iterator, next) = generator_delegate_payload(point)?;
        let iterator = self.generator_delegate_value(iterator)?;
        if !matches!(iterator, Value::Object(_) | Value::Native(_)) {
            return Err(corrupt("generator delegate iterator is not an object"));
        }
        Ok((iterator, self.generator_delegate_value(next)?))
    }

    fn generator_delegate_value(&mut self, record: &[u8]) -> Result<Value, StoreError> {
        let value = self.required_frame_value(record)?;
        check_delegate_value_encoding(&value, record)?;
        Ok(value)
    }

    pub(crate) fn has_literal_owner(&mut self, target: ObjectId) -> Result<bool, StoreError> {
        let limit =
            OBJECT_LITERAL_OWNER_BYTES + usize::from(self.script_profile().supports_generators());
        Ok(self
            .group
            .read_bounded(&object_literal_owner_key(target), limit)?
            .is_some())
    }

    pub(crate) fn check_literal_owner(
        &mut self,
        target: ObjectId,
        id: SuspensionId,
        slot: u32,
    ) -> Result<bool, StoreError> {
        let limit =
            OBJECT_LITERAL_OWNER_BYTES + usize::from(self.script_profile().supports_generators());
        Ok(self
            .group
            .read_bounded(&object_literal_owner_key(target), limit)?
            == Some(id.literal_owner(slot)))
    }

    pub(crate) fn has_continuation_frame(
        &mut self,
        id: ContinuationId,
    ) -> Result<bool, StoreError> {
        Ok(self.group.read_bounded(&frame_key(id), 256)?.is_some()
            || self.group.read_bounded(&root_key(id), 1)?.is_some())
    }

    pub(crate) fn continuation_header(
        &mut self,
        id: ContinuationId,
    ) -> Result<SuspendedHeader, StoreError> {
        require_continuation_id(id)?;
        check_root_marker(&self.required_frame_record(root_key(id), 1)?)?;
        self.read_continuation_header(id)
    }

    fn read_continuation_header(
        &mut self,
        id: ContinuationId,
    ) -> Result<SuspendedHeader, StoreError> {
        let profile = self.script_profile();
        let size = async_header_size(profile) + 4 * usize::from(profile.supports_base_classes());
        let record = self.required_frame_record(frame_key(id), size)?;
        decode_async_header(&record, profile)
    }

    pub(crate) fn continuation_scope(
        &mut self,
        id: impl Into<SuspensionId>,
        index: u32,
    ) -> Result<Option<ObjectId>, StoreError> {
        decode_scope(&self.required_frame_record(scope_key(id, index), 9)?)
    }

    pub(crate) fn continuation_receiver(
        &mut self,
        id: impl Into<SuspensionId>,
    ) -> Result<Value, StoreError> {
        let id = id.into();
        let bytes = self.required_frame_record(value_key(id, 0), MAX_VALUE_BYTES)?;
        self.suspension_value(id, &bytes)
    }

    pub(crate) fn continuation_operand(
        &mut self,
        id: impl Into<SuspensionId>,
        index: u32,
    ) -> Result<Value, StoreError> {
        if index >= MAX_OPERANDS {
            return Err(corrupt("invalid async frame operand index"));
        }
        let id = id.into();
        let bytes = self.required_frame_record(operand_key(id, index), MAX_VALUE_BYTES)?;
        self.suspension_value(id, &bytes)
    }

    pub(crate) fn continuation_completion(
        &mut self,
        id: impl Into<SuspensionId>,
    ) -> Result<Option<Value>, StoreError> {
        self.optional_frame_value(id, 1)
    }

    pub(crate) fn continuation_saved_completion(
        &mut self,
        id: impl Into<SuspensionId>,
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
        id: impl Into<SuspensionId>,
        index: u32,
    ) -> Result<PendingCompletion, StoreError> {
        if index >= MAX_PENDING {
            return Err(corrupt("invalid async pending completion index"));
        }
        let id = id.into();
        let record = self.required_frame_record(
            pending_key(id, index),
            PENDING_PREFIX_BYTES + 1 + MAX_VALUE_BYTES,
        )?;
        self.decode_pending_frame_value(id, &record)
    }

    pub(crate) fn decode_pending_frame_value(
        &mut self,
        id: SuspensionId,
        record: &[u8],
    ) -> Result<PendingCompletion, StoreError> {
        let (region, kind) = pending_selector(record)?;
        let value = self.decode_optional_frame_value(id, &record[PENDING_PREFIX_BYTES..])?;
        let pending = PendingCompletion {
            region,
            kind,
            value,
        };
        pending.validate()?;
        Ok(pending)
    }

    pub(crate) fn continuation_close_record(
        &mut self,
        id: ContinuationId,
        required: bool,
    ) -> Result<Option<Vec<u8>>, StoreError> {
        require_continuation_id(id)?;
        let limit = if required {
            PENDING_PREFIX_BYTES + 1 + MAX_VALUE_BYTES
        } else {
            0
        };
        let record = self.group.read_bounded(&async_close_key(id), limit)?;
        if record.is_some() != required {
            return Err(corrupt("missing or unexpected async iterator close point"));
        }
        Ok(record)
    }

    pub(crate) fn continuation_close_value(&mut self, record: &[u8]) -> Result<Value, StoreError> {
        close_selector(record)?;
        self.canonical_frame_value(&record[PENDING_PREFIX_BYTES + 1..])
    }

    /// Read and validate a loop point's fixed fields before processing its Values.
    pub(crate) fn continuation_loop(
        &mut self,
        id: impl Into<SuspensionId>,
        index: u32,
        acquire_offset: u32,
        async_loop: bool,
    ) -> Result<EncodedLoop, StoreError> {
        let id = id.into();
        if !self.script_profile().has_iterators()
            || index >= MAX_FOR_OF_LOOPS
            || (async_loop
                && (matches!(id, SuspensionId::Generator(_))
                    || !self.script_profile().supports_async_iteration()))
        {
            return Err(corrupt("invalid async for-of slot"));
        }
        let record = self.required_frame_record(
            for_of_key(id, index),
            FOR_OF_PREFIX_BYTES + 2 * MAX_VALUE_BYTES,
        )?;
        Self::decode_open_iterator(record, acquire_offset, async_loop)
    }

    pub(crate) fn continuation_object_literal(
        &mut self,
        id: impl Into<SuspensionId>,
        slot: u32,
    ) -> Result<SuspendedObjectLiteral, StoreError> {
        let id = id.into();
        nonzero_word(&id.word().to_be_bytes())?;
        if !self.script_profile().has_object_rest_spread() || slot >= MAX_PENDING {
            return Err(corrupt("invalid continuation object literal slot"));
        }
        let record =
            self.required_frame_record(object_literal_key(id, slot), OBJECT_LITERAL_SLOT_BYTES)?;
        SuspendedObjectLiteral::decode(&record)
    }

    pub(crate) fn continuation_spread(
        &mut self,
        id: impl Into<SuspensionId>,
        slot: u32,
    ) -> Result<SuspendedSpread, StoreError> {
        let id = id.into();
        nonzero_word(&id.word().to_be_bytes())?;
        if !self.script_profile().has_spread() || slot >= MAX_PENDING {
            return Err(corrupt("invalid continuation spread slot"));
        }
        let record = self.required_frame_record(spread_key(id, slot), SPREAD_SLOT_BYTES)?;
        SuspendedSpread::decode(&record)
    }

    pub(crate) fn continuation_for_in(
        &mut self,
        id: impl Into<SuspensionId>,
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

    pub(crate) fn decode_open_iterator(
        record: Vec<u8>,
        acquire_offset: u32,
        allow_adaptor: bool,
    ) -> Result<EncodedLoop, StoreError> {
        let next_start = open_iterator_next_start(&record, acquire_offset, allow_adaptor)?;
        Ok(EncodedLoop {
            adapted: record[4] == 1,
            canonical: allow_adaptor,
            record,
            next_start,
        })
    }

    /// A completed pattern owns no iterator or next-method edge.
    pub(crate) fn continuation_pattern(
        &mut self,
        id: impl Into<SuspensionId>,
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
        Self::decode_pattern_slot(record, offset)
    }

    pub(crate) fn decode_pattern_slot(
        record: Vec<u8>,
        offset: u32,
    ) -> Result<Option<EncodedLoop>, StoreError> {
        if let [offset_bytes @ .., 1] = record.as_slice() {
            if offset_bytes.len() == 4 && u32_record(offset_bytes)? == offset {
                return Ok(None);
            }
        }
        Self::decode_open_iterator(record, offset, false).map(Some)
    }

    pub(crate) fn continuation_reference(
        &mut self,
        id: impl Into<SuspensionId>,
        index: u32,
        offset: u32,
    ) -> Result<ReferenceBase, StoreError> {
        if !self.script_profile().has_patterns() || index >= MAX_PENDING {
            return Err(corrupt("invalid async binding reference slot"));
        }
        let id = id.into();
        let record = self.required_frame_record(reference_key(id, index), 13)?;
        decode_binding_reference(&record, offset, id, self.script_profile())
    }

    pub(crate) fn continuation_iterator_value(
        &mut self,
        encoded: &EncodedLoop,
    ) -> Result<Value, StoreError> {
        let bytes = &encoded.record[FOR_OF_PREFIX_BYTES..encoded.next_start];
        let iterator = if encoded.canonical {
            self.canonical_frame_value(bytes)?
        } else {
            self.required_frame_value(bytes)?
        };
        if !matches!(iterator, Value::Object(_) | Value::Native(_)) {
            return Err(corrupt("async for-of iterator is not an object"));
        }
        Ok(iterator)
    }

    pub(crate) fn continuation_next_value(
        &mut self,
        encoded: &EncodedLoop,
    ) -> Result<Value, StoreError> {
        let bytes = &encoded.record[encoded.next_start..];
        if encoded.canonical {
            self.canonical_frame_value(bytes)
        } else {
            self.required_frame_value(bytes)
        }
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

    fn canonical_frame_value(&mut self, bytes: &[u8]) -> Result<Value, StoreError> {
        let value = self.required_frame_value(bytes)?;
        check_canonical_frame_encoding(&value, bytes)?;
        if let Value::DynamicSymbol(id) = value {
            self.symbol_meta(id)?;
        }
        Ok(value)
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
        id: impl Into<SuspensionId>,
        index: u32,
    ) -> Result<Option<Value>, StoreError> {
        let id = id.into();
        let record = self.required_frame_record(value_key(id, index), 1 + MAX_VALUE_BYTES)?;
        self.decode_optional_frame_value(id, &record)
    }

    pub(crate) fn suspension_value(
        &mut self,
        id: SuspensionId,
        record: &[u8],
    ) -> Result<Value, StoreError> {
        if matches!(id, SuspensionId::AsyncGenerator(_)) {
            self.canonical_frame_value(record)
        } else {
            self.required_frame_value(record)
        }
    }

    pub(crate) fn decode_optional_frame_value(
        &mut self,
        id: SuspensionId,
        record: &[u8],
    ) -> Result<Option<Value>, StoreError> {
        optional_frame_payload(record)?
            .map(|bytes| self.suspension_value(id, bytes))
            .transpose()
    }
}

pub(super) fn publication_iterator_payload(
    record: &[u8],
    binding_pattern: bool,
) -> Result<Option<(&[u8], &[u8])>, StoreError> {
    let offset = u32_record(
        record
            .get(..4)
            .ok_or_else(|| corrupt("missing iterator offset"))?,
    )?;
    if binding_pattern && matches!(record, [_, _, _, _, 1]) {
        // A completed binding pattern has no iterator or next method.
        return Ok(None);
    }
    let next_start = open_iterator_next_start(record, offset, true)?;
    Ok(Some((
        &record[FOR_OF_PREFIX_BYTES..next_start],
        &record[next_start..],
    )))
}

pub(super) fn open_iterator_next_start(
    record: &[u8],
    acquire_offset: u32,
    allow_adaptor: bool,
) -> Result<usize, StoreError> {
    if record.len() < FOR_OF_PREFIX_BYTES
        || u32_record(&record[..4])? != acquire_offset
        || !(record[4] == 0 || (allow_adaptor && record[4] == 1))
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
    Ok(next_start)
}

pub(super) fn decode_binding_reference(
    record: &[u8],
    offset: u32,
    id: SuspensionId,
    profile: crate::compiler::ScriptProfile,
) -> Result<ReferenceBase, StoreError> {
    if record.get(..4) != Some(offset.to_be_bytes().as_slice()) {
        return Err(corrupt("invalid binding reference offset"));
    }
    match &record[4..] {
        [0, bytes @ ..] => ObjectId::read(bytes).map(ReferenceBase::Scope),
        [1] => Ok(ReferenceBase::Global),
        [2] => Ok(ReferenceBase::Unresolvable),
        [3] if id.supports_script_lexical_reference(profile) => Ok(ReferenceBase::ScriptLexical),
        _ => Err(corrupt("invalid binding reference record")),
    }
}

pub(super) fn decode_scope(record: &[u8]) -> Result<Option<ObjectId>, StoreError> {
    match record {
        [0] => Ok(None),
        [1, bytes @ ..] => Ok(Some(ObjectId::read(bytes)?)),
        _ => Err(corrupt("invalid async frame scope")),
    }
}

pub(super) fn optional_frame_payload(record: &[u8]) -> Result<Option<&[u8]>, StoreError> {
    match record {
        [0] => Ok(None),
        [1, bytes @ ..] => Ok(Some(bytes)),
        _ => Err(corrupt("invalid async optional frame value")),
    }
}

pub(super) fn pending_selector(record: &[u8]) -> Result<(u32, PendingKind), StoreError> {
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
    Ok((region, kind))
}

pub(crate) fn close_selector(record: &[u8]) -> Result<(u32, PendingKind), StoreError> {
    let (offset, kind) = pending_selector(record)?;
    if kind == PendingKind::Normal
        || record.len() <= PENDING_PREFIX_BYTES + 1
        || record.len() > PENDING_PREFIX_BYTES + 1 + MAX_VALUE_BYTES
        || record[PENDING_PREFIX_BYTES] != 1
    {
        return Err(corrupt("invalid async iterator close completion"));
    }
    Ok((offset, kind))
}

pub(crate) fn async_close_key(id: ContinuationId) -> PointKey {
    PointKey {
        space: Space::Execution,
        key: [ASYNC_CLOSE_PREFIX, &id.0.to_be_bytes()].concat(),
    }
}

/// Select a verified async continuation without decoding the close payload.
pub(crate) fn async_frame_site(
    program: &crate::compiler::ScriptProgram,
    profile: crate::compiler::ScriptProfile,
    function: usize,
    offset: u32,
    close: Option<&[u8]>,
) -> Result<(crate::compiler::AwaitSite, AsyncResumeMode), StoreError> {
    use crate::compiler::CompletionKind;
    if profile.supports_async_iteration() && offset & ASYNC_CLOSE_BIT != 0 {
        let (acquire, kind) =
            close_selector(close.ok_or_else(|| corrupt("missing async iterator close point"))?)?;
        let (completion, target) = match kind {
            PendingKind::Return => (CompletionKind::Return, None),
            PendingKind::Throw => (CompletionKind::Throw, None),
            PendingKind::Break(target) => (CompletionKind::Break, Some(target as usize)),
            PendingKind::Continue(target) => (CompletionKind::Continue, Some(target as usize)),
            PendingKind::Normal => return Err(corrupt("normal async iterator close completion")),
        };
        let site = program
            .for_await_close_site_at_offset(
                function,
                offset & !ASYNC_CLOSE_BIT,
                acquire,
                completion,
                target,
            )
            .ok_or_else(|| corrupt("invalid verified async iterator close site"))?;
        return Ok((site, AsyncResumeMode::Close { acquire, kind }));
    }
    if close.is_some() {
        return Err(corrupt("unexpected async iterator close point"));
    }
    if let Some(site) = program.await_site_at_offset(function, offset) {
        return Ok((site, AsyncResumeMode::Await));
    }
    if profile.supports_async_iteration() {
        if let Some(site) = program.for_await_step_site_at_offset(function, offset) {
            return Ok((site, AsyncResumeMode::Step));
        }
    }
    Err(corrupt("continuation site is not a reachable Await"))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum AsyncResumeMode {
    Await,
    Step,
    Close { acquire: u32, kind: PendingKind },
}

impl PendingCompletion {
    pub(crate) fn async_close_change(&self, id: ContinuationId) -> Result<Change, StoreError> {
        let record = self.encode()?;
        close_selector(&record)?;
        Ok(Change::Put(async_close_key(id), record))
    }

    pub(crate) fn signature(&self) -> crate::compiler::PendingSignature {
        use crate::compiler::{CompletionKind, PendingSignature};
        let (kind, target) = match self.kind {
            PendingKind::Normal => (CompletionKind::Normal, None),
            PendingKind::Return => (CompletionKind::Return, None),
            PendingKind::Throw => (CompletionKind::Throw, None),
            PendingKind::Break(target) => (CompletionKind::Break, Some(target as usize)),
            PendingKind::Continue(target) => (CompletionKind::Continue, Some(target as usize)),
        };
        PendingSignature {
            region: self.region as usize,
            kind,
            target,
        }
    }

    pub(super) fn validate(&self) -> Result<(), StoreError> {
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
    pub(crate) fn encode(&self) -> Result<Vec<u8>, StoreError> {
        if !matches!(self.iterator, Value::Object(_) | Value::Native(_)) {
            return Err(corrupt("async for-of iterator is not an object"));
        }
        let iterator = encode_frame_value(&self.iterator)?;
        let next = encode_frame_value(&self.next)?;
        let mut record = Vec::with_capacity(FOR_OF_PREFIX_BYTES + iterator.len() + next.len());
        record.extend(self.acquire_offset.to_be_bytes());
        record.push(u8::from(self.adapted));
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
    id: SuspensionId,
    index: u32,
    value: &Value,
    optional: bool,
) -> Result<Change, StoreError> {
    let record = encode_frame_value(value)?;
    let record = if optional { tagged(1, record) } else { record };
    Ok(Change::Put(value_key(id, index), record))
}

fn optional_value_change(
    id: SuspensionId,
    index: u32,
    value: Option<&Value>,
) -> Result<Change, StoreError> {
    match value {
        Some(value) => value_change(id, index, value, true),
        None => Ok(Change::Put(value_key(id, index), vec![0])),
    }
}

pub(crate) fn valid_delegate_lengths(total: usize, first: usize) -> bool {
    (1..=MAX_VALUE_BYTES).contains(&first)
        && (5 + first..=4 + first + MAX_VALUE_BYTES).contains(&total)
}

pub(super) fn check_canonical_frame_encoding(
    value: &Value,
    record: &[u8],
) -> Result<(), StoreError> {
    if encode_value(value) != record {
        return Err(corrupt("noncanonical async iterator frame value"));
    }
    Ok(())
}

pub(super) fn check_delegate_value_encoding(
    value: &Value,
    record: &[u8],
) -> Result<(), StoreError> {
    if matches!(value, Value::Native(_)) && encode_value(value) != record {
        return Err(corrupt("noncanonical generator delegate reference"));
    }
    Ok(())
}

pub(crate) fn generator_delegate_payload(point: &[u8]) -> Result<(&[u8], &[u8]), StoreError> {
    let len = u32_record(
        point
            .get(..4)
            .ok_or_else(|| corrupt("truncated generator delegate"))?,
    )? as usize;
    if !valid_delegate_lengths(point.len(), len) {
        return Err(corrupt("invalid generator delegate lengths"));
    }
    Ok((&point[4..4 + len], &point[4 + len..]))
}

pub(crate) fn generator_delegate_change(
    id: ObjectId,
    iterator: &Value,
    next: &Value,
) -> Result<Change, StoreError> {
    let iterator = encode_frame_value(iterator)?;
    let next = encode_frame_value(next)?;
    let point = [&(iterator.len() as u32).to_be_bytes()[..], &iterator, &next].concat();
    Ok(Change::Put(generator_key(b"delegate/", id, None), point))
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

const ASYNC_ROOT_PREFIX: &[u8] = b"script-async/";

pub(super) fn root_key(id: ContinuationId) -> PointKey {
    frame_point(Space::Root, ASYNC_ROOT_PREFIX, id)
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
pub(super) fn inventory_root_frame(
    key: &[u8],
    record: &[u8],
) -> Result<Option<(ContinuationId, PointKey)>, StoreError> {
    let Some(id) = key.strip_prefix(ASYNC_ROOT_PREFIX) else {
        return Ok(None);
    };
    let id = ContinuationId(u64_record(id)?);
    require_continuation_id(id)?;
    check_root_marker(record)?;
    Ok(Some((id, frame_key(id))))
}

fn check_root_marker(record: &[u8]) -> Result<(), StoreError> {
    if record != [1] {
        return Err(corrupt("invalid async execution root"));
    }
    Ok(())
}

const ASYNC_SLOT_PREFIX: &[u8] = b"script-async-";
const VALUE_SUFFIX: &[u8] = b"value/";
const PENDING_SUFFIX: &[u8] = b"pending/";
const FOR_OF_SUFFIX: &[u8] = b"for-of/";
const FOR_IN_SUFFIX: &[u8] = b"for-in/";
const PATTERN_SUFFIX: &[u8] = b"binding-iterator/";
const REFERENCE_SUFFIX: &[u8] = b"binding-reference/";
const SPREAD_SUFFIX: &[u8] = b"spread/";
const LITERAL_SUFFIX: &[u8] = b"object-literal/";
const OBJECT_LITERAL_OWNER_PREFIX: &[u8] = b"script-object-literal-owner/";
const SCOPE_SUFFIX: &[u8] = b"scope/";
const ASYNC_FRAME_PREFIX: &[u8] = b"script-async-frame/";

pub(super) fn frame_key(id: ContinuationId) -> PointKey {
    frame_point(Space::Execution, ASYNC_FRAME_PREFIX, id)
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
pub(super) fn inventory_frame_header(
    key: &[u8],
    record: &[u8],
    profile: crate::compiler::ScriptProfile,
) -> Result<Option<(ContinuationId, SuspendedHeader)>, StoreError> {
    let Some(id) = key.strip_prefix(ASYNC_FRAME_PREFIX) else {
        return Ok(None);
    };
    let id = ContinuationId(nonzero_word(id)?);
    decode_async_header(record, profile).map(|header| Some((id, header)))
}

/// A locally decoded async slot encoding. Indexed value slots require the
/// owning header to distinguish operands from saved completions.
#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AsyncSlotEncoding {
    /// Required undefined or absent optional value.
    Empty,
    Required,
    PresentOptional,
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
pub(super) struct InventorySlot {
    pub frame: ContinuationId,
    pub index: u32,
    pub payload: InventorySlotPayload,
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
pub(super) enum InventorySlotPayload {
    Scope(Option<ObjectId>),
    Value(AsyncSlotEncoding, Value),
    Pending(PendingCompletion),
    ForOf(SuspendedLoop),
    ForIn(SuspendedForIn),
    Pattern(SuspendedPattern),
    Reference(SuspendedReference),
    Spread(SuspendedSpread),
    Literal(SuspendedObjectLiteral),
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
pub(super) fn inventory_value(
    payload: &[u8],
    profile: crate::compiler::ScriptProfile,
) -> Result<Value, StoreError> {
    if payload.len() > MAX_VALUE_BYTES {
        return Err(corrupt("async frame value exceeds heap bounds"));
    }
    decode_value_for_profile(payload, profile)
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
pub(super) fn inventory_scope_or_value_slot(
    key: &[u8],
    record: &[u8],
    profile: crate::compiler::ScriptProfile,
) -> Result<Option<InventorySlot>, StoreError> {
    if !key
        .strip_prefix(ASYNC_SLOT_PREFIX)
        .is_some_and(|suffix| suffix.starts_with(SCOPE_SUFFIX) || suffix.starts_with(VALUE_SUFFIX))
    {
        return Ok(None);
    }
    inventory_slot(key, record, profile)
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
pub(super) fn inventory_slot(
    key: &[u8],
    record: &[u8],
    profile: crate::compiler::ScriptProfile,
) -> Result<Option<InventorySlot>, StoreError> {
    use InventorySlotPayload::*;

    let Some(suffix) = key.strip_prefix(ASYNC_SLOT_PREFIX) else {
        return Ok(None);
    };
    let Some((family, limit, address)) = [
        (SCOPE_SUFFIX, MAX_SCOPES),
        (VALUE_SUFFIX, 2 + MAX_OPERANDS + MAX_COMPLETIONS),
        (PENDING_SUFFIX, MAX_PENDING),
        (FOR_OF_SUFFIX, MAX_FOR_OF_LOOPS),
        (FOR_IN_SUFFIX, MAX_FOR_OF_LOOPS),
        (PATTERN_SUFFIX, MAX_PENDING),
        (REFERENCE_SUFFIX, MAX_PENDING),
        (SPREAD_SUFFIX, MAX_PENDING),
        (LITERAL_SUFFIX, MAX_PENDING),
    ]
    .into_iter()
    .find_map(|(family, limit)| {
        suffix
            .strip_prefix(family)
            .map(|address| (family, limit, address))
    }) else {
        return Ok(None);
    };
    let (id, index) = address
        .split_at_checked(8)
        .ok_or_else(|| corrupt("short async frame slot key"))?;
    let frame = ContinuationId(nonzero_word(id)?);
    let index = u32_record(index)?;
    if index >= limit {
        return Err(corrupt("invalid async frame slot index"));
    }
    let offset = || {
        u32_record(
            record
                .get(..4)
                .ok_or_else(|| corrupt("missing async slot offset"))?,
        )
    };
    let open_iterator = || {
        let acquire_offset = offset()?;
        let next_start = open_iterator_next_start(record, acquire_offset, false)?;
        let iterator = inventory_value(&record[FOR_OF_PREFIX_BYTES..next_start], profile)?;
        if !matches!(iterator, super::Value::Object(_) | super::Value::Native(_)) {
            return Err(corrupt("async for-of iterator is not an object"));
        }
        Ok(SuspendedLoop {
            acquire_offset,
            adapted: false,
            iterator,
            next: inventory_value(&record[next_start..], profile)?,
        })
    };
    let payload = match family {
        SCOPE_SUFFIX => Scope(decode_scope(record)?),
        VALUE_SUFFIX => {
            // [0] is either required undefined or absent optional. [1] is
            // required null. The header selects the encoding for each index.
            let (encoding, payload) = match record {
                [0] => (AsyncSlotEncoding::Empty, record),
                [1, value @ ..] if !value.is_empty() => (AsyncSlotEncoding::PresentOptional, value),
                _ => (AsyncSlotEncoding::Required, record),
            };
            if matches!(
                (index, encoding),
                (0, AsyncSlotEncoding::PresentOptional) | (1, AsyncSlotEncoding::Required)
            ) {
                return Err(corrupt("invalid fixed async frame value encoding"));
            }
            Value(encoding, inventory_value(payload, profile)?)
        }
        PENDING_SUFFIX => {
            let (region, kind) = pending_selector(record)?;
            let value = optional_frame_payload(&record[PENDING_PREFIX_BYTES..])?
                .map(|payload| inventory_value(payload, profile))
                .transpose()?;
            let pending = PendingCompletion {
                region,
                kind,
                value,
            };
            pending.validate()?;
            Pending(pending)
        }
        FOR_OF_SUFFIX => ForOf(open_iterator()?),
        FOR_IN_SUFFIX => ForIn(SuspendedForIn::decode(record)?),
        PATTERN_SUFFIX => {
            let pattern = if record.len() == 5 && record[4] == 1 {
                SuspendedPattern::Done {
                    acquire_offset: offset()?,
                }
            } else {
                SuspendedPattern::Open(open_iterator()?)
            };
            Pattern(pattern)
        }
        REFERENCE_SUFFIX => {
            let resolve_offset = offset()?;
            Reference(SuspendedReference {
                resolve_offset,
                base: decode_binding_reference(record, resolve_offset, frame.into(), profile)?,
            })
        }
        SPREAD_SUFFIX => Spread(SuspendedSpread::decode(record)?),
        LITERAL_SUFFIX => Literal(SuspendedObjectLiteral::decode(record)?),
        _ => unreachable!("recognized async slot family"),
    };
    Ok(Some(InventorySlot {
        frame,
        index,
        payload,
    }))
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
pub(super) fn inventory_literal_owner(
    key: &[u8],
    record: &[u8],
) -> Result<Option<(ObjectId, ObjectLiteralOwner)>, StoreError> {
    let Some(key) = key.strip_prefix(OBJECT_LITERAL_OWNER_PREFIX) else {
        return Ok(None);
    };
    let (frame, slot) = record
        .split_at_checked(8)
        .ok_or_else(|| corrupt("short async literal owner record"))?;
    let frame = ContinuationId(nonzero_word(frame)?);
    let slot = u32_record(slot)?;
    if slot >= MAX_PENDING {
        return Err(corrupt("invalid async literal owner slot"));
    }
    Ok(Some((
        ObjectId::read(key)?,
        ObjectLiteralOwner { frame, slot },
    )))
}

fn generator_point(suffix: &[u8], id: SuspensionId, slot: Option<u32>) -> PointKey {
    match id {
        SuspensionId::Generator(id) => generator_key(suffix, id, slot),
        SuspensionId::AsyncGenerator(id) => {
            let table = [b"-".as_slice(), suffix].concat();
            let bytes = slot.map(u32::to_be_bytes);
            super::async_generators::key(
                &table,
                id.0,
                bytes.as_ref().map_or(&[], |slot| slot.as_slice()),
            )
        }
        SuspensionId::Async(_) => unreachable!("ordinary async generator table"),
    }
}

fn suspension_slot(suffix: &[u8], id: SuspensionId, slot: u32) -> PointKey {
    match id {
        SuspensionId::Async(id) => slot_point(&[ASYNC_SLOT_PREFIX, suffix].concat(), id, slot),
        id => generator_point(suffix, id, Some(slot)),
    }
}

pub(crate) fn operand_key(id: impl Into<SuspensionId>, index: u32) -> PointKey {
    value_key(id, 2 + index)
}

pub(crate) fn value_key(id: impl Into<SuspensionId>, index: u32) -> PointKey {
    suspension_slot(VALUE_SUFFIX, id.into(), index)
}

pub(super) fn scope_key(id: impl Into<SuspensionId>, index: u32) -> PointKey {
    suspension_slot(SCOPE_SUFFIX, id.into(), index)
}

pub(crate) fn pending_key(id: impl Into<SuspensionId>, index: u32) -> PointKey {
    suspension_slot(PENDING_SUFFIX, id.into(), index)
}

pub(crate) fn pattern_key(id: impl Into<SuspensionId>, index: u32) -> PointKey {
    suspension_slot(PATTERN_SUFFIX, id.into(), index)
}

pub(super) fn reference_key(id: impl Into<SuspensionId>, index: u32) -> PointKey {
    suspension_slot(REFERENCE_SUFFIX, id.into(), index)
}

pub(crate) fn object_literal_key(id: impl Into<SuspensionId>, slot: u32) -> PointKey {
    suspension_slot(LITERAL_SUFFIX, id.into(), slot)
}

pub(crate) fn object_literal_owner_key(target: ObjectId) -> PointKey {
    let mut key = OBJECT_LITERAL_OWNER_PREFIX.to_vec();
    key.extend(target.to_bytes());
    PointKey {
        space: Space::Execution,
        key,
    }
}

pub(crate) fn spread_key(id: impl Into<SuspensionId>, index: u32) -> PointKey {
    suspension_slot(SPREAD_SUFFIX, id.into(), index)
}

pub(crate) fn for_in_key(id: impl Into<SuspensionId>, index: u32) -> PointKey {
    suspension_slot(FOR_IN_SUFFIX, id.into(), index)
}

pub(crate) fn for_of_key(id: impl Into<SuspensionId>, index: u32) -> PointKey {
    suspension_slot(FOR_OF_SUFFIX, id.into(), index)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{MemoryStore, NextHead, Publication, Store, StoreErrorKind};
    use pigiron_promise_jobs::{JobQueue, Registration, ValueId};

    fn frame(callee: ObjectId, global: ObjectId, awaited: PromiseId) -> Suspended<SuspendedHeader> {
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
                class_count: None,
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
    fn script_lexical_reference_tag_has_profile_specific_frame_kinds() {
        use crate::compiler::ScriptProfile;
        let offset = 0x1234;
        for profile in [
            ScriptProfile::AsyncGenerators,
            ScriptProfile::AssignmentPatterns,
        ] {
            let store = MemoryStore::new();
            let mut group = store.begin(None).unwrap();
            if profile == ScriptProfile::AssignmentPatterns {
                group.enable_assignment_patterns_format().unwrap();
            } else {
                group.enable_async_generators_format().unwrap();
            }
            group.begin_delivery().unwrap();

            let point = [0, 0, 0x12, 0x34, 3];
            let ids = [
                SuspensionId::Async(ContinuationId(1)),
                SuspensionId::Generator(ObjectId::from_bytes(2_u64.to_be_bytes())),
                SuspensionId::AsyncGenerator(ContinuationId(3)),
            ];
            for id in ids {
                let key = reference_key(id, 0);
                group
                    .stage(&[Change::Put(key.clone(), point.to_vec())], &[])
                    .unwrap();
                let expected = profile == ScriptProfile::AssignmentPatterns
                    || matches!(id, SuspensionId::AsyncGenerator(_));
                let mut heap = Heap::new(&mut group);
                if expected {
                    assert_eq!(
                        heap.continuation_reference(id, 0, offset).unwrap(),
                        ReferenceBase::ScriptLexical
                    );
                } else {
                    assert!(heap.continuation_reference(id, 0, offset).is_err());
                }
                assert!(heap.continuation_reference(id, 0, offset + 1).is_err());

                let extra_byte = [&point[..], &[0]].concat();
                group.stage(&[Change::Put(key, extra_byte)], &[]).unwrap();
                assert!(Heap::new(&mut group)
                    .continuation_reference(id, 0, offset)
                    .is_err());
            }
        }
    }

    #[test]
    fn class_profile_appends_a_bounded_count_to_each_frame_header() {
        let callee = ObjectId::from_bytes(3_u64.to_be_bytes());
        let global = ObjectId::from_bytes(4_u64.to_be_bytes());
        let mut header = frame(callee, global, PromiseId(7)).header;
        header.pending_count = Some(0);
        for literal_count in [0, 1] {
            header.literal_count = literal_count;
            header.class_count = None;
            let prior_async = header.encode();
            let prior_generator = GeneratorHeader::encode(header.into());
            for count in [0, 1, 256 - literal_count] {
                header.class_count = Some(count);
                let new_async = header.encode();
                let new_generator = GeneratorHeader::encode(header.into());
                assert_eq!(new_async, [&prior_async[..], &count.to_be_bytes()].concat());
                assert_eq!(
                    new_generator,
                    [&prior_generator[..], &count.to_be_bytes()].concat()
                );
                assert_eq!(new_generator.len(), 104);
                assert_eq!(SuspendedHeader::decode(&new_async, true).unwrap(), header);
                assert_eq!(
                    GeneratorHeader::decode(&new_generator, true)
                        .unwrap()
                        .class_count,
                    Some(count)
                );
                assert!(GeneratorHeader::decode(&new_generator, false).is_err());
                assert!(GeneratorHeader::decode(&prior_generator, true).is_err());
            }
            header.class_count = Some(257 - literal_count);
            assert!(SuspendedHeader::decode(&header.encode(), true).is_err());
            assert!(
                GeneratorHeader::decode(&GeneratorHeader::encode(header.into()), true).is_err()
            );
        }
    }

    #[test]
    fn generator_header_and_delegate_use_exact_bounded_points() {
        let object = ObjectId::from_bytes(91_u64.to_be_bytes());
        let callee = ObjectId::from_bytes(3_u64.to_be_bytes());
        let global = ObjectId::from_bytes(4_u64.to_be_bytes());
        let mut header: FrameLayout = frame(callee, global, PromiseId(7)).header.into();
        header.pending_count = Some(0);
        header.spread_count = 1;
        let bytes = GeneratorHeader::encode(header);
        let mut expected = vec![0xa5; 32];
        for field in [2_u32, 0x1234] {
            expected.extend(field.to_be_bytes());
        }
        for field in [3_u64, 0, 4] {
            expected.extend(field.to_be_bytes());
        }
        for count in [2_u32, 5, 0, 0, 0, 0, 0, 1, 0] {
            expected.extend(count.to_be_bytes());
        }
        assert_eq!(bytes, expected);
        let decoded = GeneratorHeader::decode(&bytes, false).unwrap();
        assert!(decoded.layout(1, 2).is_ok());
        assert!(decoded.layout(1, 1).is_err());
        assert!(decoded.layout(0, MAX_COMPLETIONS as usize + 1).is_err());
        assert!(GeneratorHeader::decode(&bytes[..99], false).is_err());
        let mut oversized = bytes;
        oversized[64..68].copy_from_slice(&(MAX_SCOPES + 1).to_be_bytes());
        assert!(GeneratorHeader::decode(&oversized, false).is_err());

        let Change::Put(key, delegate) =
            generator_delegate_change(object, &Value::Object(global), &Value::Number(-0.0))
                .unwrap()
        else {
            panic!("delegate must be written")
        };
        let expect_key = [b"script-generator-delegate/".as_slice(), &object.to_bytes()].concat();
        assert_eq!(
            key,
            PointKey {
                space: Space::Execution,
                key: expect_key
            }
        );
        let iterator = encode_value(&Value::Object(global));
        let next = encode_value(&Value::Number(-0.0));
        assert_eq!(
            generator_delegate_payload(&delegate).unwrap(),
            (iterator.as_slice(), next.as_slice())
        );
        assert!(generator_delegate_payload(&[0, 0, 0, 0, 1]).is_err());
        assert!(generator_delegate_payload(&delegate[..4 + iterator.len()]).is_err());

        let changes = header.consume_generator(object, true);
        assert_eq!(changes.len(), 10);
        assert_eq!(
            changes[0],
            Change::Delete(generator_key(b"frame/", object, None))
        );
        assert_eq!(
            changes[1],
            Change::Delete(generator_key(b"scope/", object, Some(0)))
        );
        assert_eq!(changes[9], Change::Delete(key));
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
        assert_eq!(
            SuspendedHeader::decode(&header, false).unwrap(),
            frame.header
        );
        let mut invalid = header;
        invalid[120] = 0;
        assert!(SuspendedHeader::decode(&invalid, false).is_err());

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
        assert_eq!(
            SuspendedHeader::decode(&header, false).unwrap(),
            frame.header
        );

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
            assert!(SuspendedHeader::decode(&truncated, false).is_err());
        }
        let mut trailing = frame.header.encode();
        trailing.push(0);
        assert!(SuspendedHeader::decode(&trailing, false).is_err());
        for (offset, byte) in [(35, 0), (71, 0), (80, 2), (89, 1), (93, 1), (97, 1)] {
            let mut malformed = frame.header.encode();
            malformed[offset] = byte;
            assert!(SuspendedHeader::decode(&malformed, false).is_err());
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
            adapted: false,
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
        let slot = heap.continuation_loop(id, 0, acquire, false).unwrap();
        assert_eq!(heap.continuation_iterator_value(&slot).unwrap(), iterator);
        assert_eq!(heap.continuation_next_value(&slot).unwrap(), next);
        assert!(heap.continuation_loop(id, 0, acquire + 1, false).is_err());
        assert!(heap.continuation_loop(id, 1, acquire, false).is_err());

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
            assert!(heap.continuation_loop(id, 0, acquire, false).is_err());
        }
        for invalid in [
            vec![1, 2, 3, 4, 0, 0, 0, 0, 1, 0, 0], // primitive iterator
            vec![1, 2, 3, 4, 0, 0, 0, 0, 9, 6, 0, 0, 0, 0, 0, 0, 0, 99, 0], // missing object
        ] {
            heap.stage(&[Change::Put(for_of_key(id, 0), invalid)])
                .unwrap();
            let slot = heap.continuation_loop(id, 0, acquire, false).unwrap();
            assert!(heap.continuation_iterator_value(&slot).is_err());
        }
        let mut trailing = canonical;
        trailing.push(0);
        heap.stage(&[Change::Put(for_of_key(id, 0), trailing)])
            .unwrap();
        let slot = heap.continuation_loop(id, 0, acquire, false).unwrap();
        assert!(heap.continuation_next_value(&slot).is_err());

        heap.stage(&[Change::Put(
            for_of_key(id, 0),
            vec![0; FOR_OF_PREFIX_BYTES + 2 * MAX_VALUE_BYTES + 1],
        )])
        .unwrap();
        assert!(heap.continuation_loop(id, 0, acquire, false).is_err());

        let legacy_store = MemoryStore::new();
        let mut legacy_group = legacy_store.begin(None).unwrap();
        legacy_group.enable_exception_format().unwrap();
        legacy_group.begin_delivery().unwrap();
        let mut legacy_heap = Heap::new(&mut legacy_group);
        legacy_heap.stage(&changes).unwrap();
        assert!(legacy_heap
            .continuation_loop(id, 0, acquire, false)
            .is_err());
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
