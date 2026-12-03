use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use super::{AwaitSite, SpreadKind};

/// Protected-region locations are instruction indices in the decoded function body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Region {
    pub try_entry: usize,
    pub catch_entry: Option<usize>,
    pub finally_entry: Option<usize>,
    pub end: usize,
    pub binding: Option<String>,
    pub patterned_catch: bool,
    pub parent: Option<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Destination {
    pub offset: usize,
    pub scope: usize,
    pub operands: usize,
    pub completions: usize,
    pub accumulator: Option<usize>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Protection {
    pub(crate) regions: Vec<Region>,
    pub(crate) destinations: Vec<Destination>,
    pub(crate) loops: BTreeMap<usize, LoopInterval>,
    pub(crate) canonical_super_keys: BTreeSet<usize>,
    pub(crate) object_literal_offsets: BTreeMap<usize, u32>,
    pub(crate) class_offsets: BTreeMap<usize, u32>,
    pub(crate) class_method_owners: BTreeMap<usize, usize>,
    pub(crate) spread_offsets: BTreeMap<usize, u32>,
    pub(crate) destination_depths: Vec<Option<usize>>,
}

/// Expected representation of a private expression operand in a saved frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExpressionOperandKind {
    PropertyKey,
    MemberReceiver,
    MemberKey,
    PrivateLogicalReceiver,
    SuperClassSnapshot,
    DerivedSuperReceiver,
    RawSuperBase,
    CanonicalSuperBase,
    RawSuperKey,
    ForInYield,
    ForOfYield,
}

/// Verified role and operand position of a private literal target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActiveObjectLiteral {
    pub begin: usize,
    pub end: usize,
    pub byte_offset: u32,
    pub operand: usize,
}

/// Verified class builder retained at a suspension site.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActiveClass {
    pub opener: usize,
    pub byte_offset: u32,
    pub end: usize,
    pub next_member: usize,
    pub preformation: bool,
    pub operand_floor: usize,
    pub scope_depth: usize,
}

/// Verified private spread builder retained at a suspension site.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActiveSpread {
    pub begin: usize,
    pub end: usize,
    pub byte_offset: u32,
    pub kind: SpreadKind,
    pub base: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoopKind {
    ForOf,
    ForAwait,
    ForIn,
}

/// Verified loop instruction sites and wire identity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoopInterval {
    pub kind: LoopKind,
    pub acquire: usize,
    pub byte_offset: u32,
    pub step: usize,
    pub repeat: usize,
    pub continue_entry: usize,
    pub exit: usize,
}

pub type ForOfLoop = LoopInterval;

/// Verified base of a live loop record at a suspension site.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActiveLoop {
    pub kind: LoopKind,
    pub acquire: usize,
    pub byte_offset: u32,
    pub scope_depth: usize,
    pub operand_depth: usize,
    pub completion_depth: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActivePattern {
    pub acquire: usize,
    pub byte_offset: u32,
    pub scope_depth: usize,
    pub operand_depth: usize,
    pub completion_depth: usize,
    pub reference_depth: usize,
    pub may_be_open: bool,
    pub may_be_done: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct BindingReference {
    pub compound: bool,
    pub resolve: usize,
    pub byte_offset: u32,
    pub explicit_scope: Option<usize>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum PatternOperandKind {
    CheckedSource,
    PropertyKey,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct BindingSuspension {
    pub(crate) patterns: Vec<ActivePattern>,
    pub(crate) references: Vec<BindingReference>,
    pub(crate) operands: Vec<(usize, PatternOperandKind)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransferKind {
    Break,
    Continue,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Try,
    Catch,
    Finally,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ActiveRegion {
    pub region: usize,
    pub phase: Phase,
    pub scope_depth: usize,
    pub operand_depth: usize,
    pub completion_depth: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum CompletionKind {
    Normal,
    Return,
    Throw,
    Break,
    Continue,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PendingSignature {
    pub region: usize,
    pub kind: CompletionKind,
    pub target: Option<usize>,
}

/// Each nonzero ID is one interned (prefix, last slot) pair; ID zero is empty.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct PendingRelation {
    pub(crate) nodes: Arc<BTreeMap<(usize, PendingSignature), usize>>,
    pub(crate) tails: Arc<BTreeSet<usize>>,
}

impl AwaitSite {
    pub fn allows_pending(&self, slots: &[PendingSignature]) -> bool {
        let Some(relation) = &self.pending else {
            return slots.is_empty();
        };
        if slots.len()
            != self
                .active_regions
                .iter()
                .filter(|r| r.phase == Phase::Finally)
                .count()
        {
            return false;
        }
        let mut id = 0;
        for &slot in slots {
            let Some(&next) = relation.nodes.get(&(id, slot)) else {
                return false;
            };
            id = next;
        }
        relation.tails.contains(&id)
    }
}
