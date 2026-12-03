//! Exact membership of ordinary async frames and their private expression points.

use std::collections::{HashMap, HashSet};

use crate::compiler::{
    ActiveLoop, AwaitSite, Function, LoopKind, Op, PatternOperandKind, ScriptProfile, SpreadKind,
};
use crate::store::Space;

use super::{
    continuation::{
        self, AsyncSlotEncoding, FrameLayout, InventorySlot, InventorySlotPayload as Payload,
        ObjectLiteralOwner, ReferenceBase, SuspendedObjectLiteral, SuspendedPattern,
        SuspendedSpread,
    },
    corrupt, enumerations, u32_record, u64_record, value_edge, FrameRecord, InventoryPoint,
    ObjectId, ObjectKind, PointEdge, PointRole, StoreError, Value,
};
use crate::heap::spread::{
    decode_spread_value, SpreadHeader, SpreadOwner, MAX_SPREAD_ENTRIES, MAX_SPREAD_TOTAL_BYTES,
    MAX_SPREAD_TOTAL_ENTRIES, MAX_SPREAD_VALUE_BYTES, SPREAD_BUILDER_PREFIX, SPREAD_CALLEE_PREFIX,
    SPREAD_ENTRY_PREFIX, SPREAD_RECEIVER_PREFIX,
};

pub(super) enum Companion {
    LiteralOwner(ObjectId, ObjectLiteralOwner),
    Builder(u64, SpreadHeader),
    Callee(u64, Option<PointEdge>, usize),
    Receiver(u64, Option<PointEdge>, usize),
    Entry(u64, u32, u32, Option<PointEdge>, usize),
}

impl Companion {
    pub(super) fn edge(&self) -> Option<&PointEdge> {
        match self {
            Self::Callee(_, edge, _)
            | Self::Receiver(_, edge, _)
            | Self::Entry(_, _, _, edge, _) => edge.as_ref(),
            _ => None,
        }
    }
}

pub(super) fn classify_companion(
    key: &[u8],
    record: &[u8],
    profile: ScriptProfile,
) -> Result<Option<Companion>, StoreError> {
    if let Some((target, owner)) = continuation::inventory_literal_owner(key, record)? {
        return Ok(Some(Companion::LiteralOwner(target, owner)));
    }
    let id = |bytes| {
        let id = u64_record(bytes)?;
        if id == 0 {
            return Err(corrupt("zero inventory spread builder identity"));
        }
        Ok(id)
    };
    if let Some(key) = key.strip_prefix(SPREAD_BUILDER_PREFIX) {
        return Ok(Some(Companion::Builder(
            id(key)?,
            SpreadHeader::decode(record)?,
        )));
    }
    let value = |record: &[u8]| {
        if record.len() > MAX_SPREAD_VALUE_BYTES {
            return Err(corrupt("oversized inventory spread Value"));
        }
        decode_spread_value(record, profile).map(value_edge)
    };
    if let Some(key) = key.strip_prefix(SPREAD_CALLEE_PREFIX) {
        return Ok(Some(Companion::Callee(
            id(key)?,
            value(record)?,
            record.len(),
        )));
    }
    if let Some(key) = key.strip_prefix(SPREAD_RECEIVER_PREFIX) {
        return Ok(Some(Companion::Receiver(
            id(key)?,
            value(record)?,
            record.len(),
        )));
    }
    if let Some(key) = key.strip_prefix(SPREAD_ENTRY_PREFIX) {
        let (id_bytes, dense) = key
            .split_at_checked(8)
            .ok_or_else(|| corrupt("short inventory spread entry key"))?;
        let dense = u32_record(dense)?;
        let (index, record) = record
            .split_at_checked(4)
            .ok_or_else(|| corrupt("short inventory spread entry"))?;
        if dense >= MAX_SPREAD_ENTRIES {
            return Err(corrupt("invalid inventory spread entry index"));
        }
        return Ok(Some(Companion::Entry(
            id(id_bytes)?,
            dense,
            u32_record(index)?,
            value(record)?,
            record.len(),
        )));
    }
    Ok(None)
}

pub(super) fn reference_edge(value: &Value) -> Option<PointEdge> {
    match value {
        Value::Object(_) | Value::Native(_) | Value::Symbol(_) => value_edge(value.clone()),
        _ => None,
    }
}

fn slot_edges(slot: &InventorySlot) -> impl Iterator<Item = PointEdge> {
    let (first, second) = match &slot.payload {
        Payload::Scope(scope) => (scope.map(PointEdge::Object), None),
        Payload::Value(_, value) => (reference_edge(value), None),
        Payload::Pending(pending) => (pending.value.as_ref().and_then(reference_edge), None),
        Payload::ForOf(loop_) | Payload::Pattern(SuspendedPattern::Open(loop_)) => {
            (reference_edge(&loop_.iterator), reference_edge(&loop_.next))
        }
        Payload::Reference(reference) => (
            match reference.base {
                ReferenceBase::Scope(scope) => Some(PointEdge::Object(scope)),
                // The frame header already refers to its global and home.
                _ => None,
            },
            None,
        ),
        Payload::Literal(literal) => (Some(PointEdge::Object(literal.target)), None),
        Payload::ForIn(_)
        | Payload::Pattern(SuspendedPattern::Done { .. })
        | Payload::Spread(_) => (None, None),
    };
    first.into_iter().chain(second)
}

pub(super) fn traversal_edges(
    slot: &InventorySlot,
    unresolved: bool,
) -> impl Iterator<Item = PointEdge> {
    let suspect = unresolved
        && (slot.index == 0 && matches!(slot.payload, Payload::Value(..))
            || matches!(
                slot.payload,
                Payload::Scope(_)
                    | Payload::Reference(_)
                    | Payload::Literal(_)
                    | Payload::Pending(_)
            ));
    slot_edges(slot).filter(move |_| !suspect)
}

fn fits_layout(slot: &InventorySlot, layout: &FrameLayout) -> bool {
    let index = slot.index;
    let count = match &slot.payload {
        Payload::Scope(_) => layout.scope_count,
        Payload::Value(encoding, _) => {
            let first_saved = 2 + layout.operand_count;
            let optional = index == 1 || index >= first_saved;
            if matches!(encoding, AsyncSlotEncoding::Required) && optional
                || matches!(encoding, AsyncSlotEncoding::PresentOptional) && !optional
            {
                return false;
            }
            first_saved + layout.saved_completion_count
        }
        Payload::Pending(_) => layout.pending_count.unwrap_or(0),
        Payload::ForOf(_) => layout.loop_count,
        Payload::ForIn(_) => layout.for_in_count,
        Payload::Pattern(_) => layout.pattern_count,
        Payload::Reference(_) => layout.reference_count,
        Payload::Spread(_) => layout.spread_count,
        Payload::Literal(_) => layout.literal_count,
    };
    index < count
}

fn expected_count(layout: &FrameLayout) -> usize {
    (layout.scope_count
        + 2
        + layout.operand_count
        + layout.saved_completion_count
        + layout.pending_count.unwrap_or(0)
        + layout.loop_count
        + layout.for_in_count
        + layout.pattern_count
        + layout.reference_count
        + layout.spread_count
        + layout.literal_count) as usize
}

struct Selectors<'a> {
    site: &'a AwaitSite,
    function: &'a Function,
    for_of: Vec<&'a ActiveLoop>,
    for_in: Vec<&'a ActiveLoop>,
    finally_regions: Vec<usize>,
    strings: HashSet<usize>,
    patterns: HashMap<usize, PatternOperandKind>,
    expressions: HashMap<usize, crate::compiler::ExpressionOperandKind>,
}

impl<'a> Selectors<'a> {
    fn new(site: &'a AwaitSite, function: &'a Function) -> Self {
        Self {
            site,
            function,
            for_of: site
                .active_loops
                .iter()
                .filter(|loop_| loop_.kind == LoopKind::ForOf)
                .collect(),
            for_in: site
                .active_loops
                .iter()
                .filter(|loop_| loop_.kind == LoopKind::ForIn)
                .collect(),
            finally_regions: site
                .active_regions
                .iter()
                .filter(|region| region.phase == crate::compiler::Phase::Finally)
                .map(|region| region.region)
                .collect(),
            strings: site.string_operands.iter().copied().collect(),
            patterns: site.operand_kinds.iter().copied().collect(),
            expressions: site.expression_operands.iter().copied().collect(),
        }
    }

    fn layout(&self, header: FrameLayout, captures: &[ObjectId]) -> FrameLayout {
        FrameLayout {
            scope_count: (captures.len() + 1 + self.site.scope_entries.len()) as u32,
            operand_count: self.site.operand_count as u32,
            saved_completion_count: self.site.saved_completion_count as u32,
            pending_count: Some(self.finally_regions.len() as u32),
            loop_count: self.for_of.len() as u32,
            for_in_count: self.for_in.len() as u32,
            pattern_count: self.site.active_patterns.len() as u32,
            reference_count: self.site.binding_references.len() as u32,
            spread_count: self.site.active_spreads.len() as u32,
            literal_count: self.site.active_object_literals.len() as u32,
            ..header
        }
    }

    fn matches(&self, slot: &InventorySlot) -> bool {
        let index = slot.index as usize;
        match &slot.payload {
            Payload::Scope(_) => true,
            Payload::Value(encoding, _) if index == 1 => {
                !self.site.requires_empty_completion || *encoding == AsyncSlotEncoding::Empty
            }
            Payload::Value(_, value) if (2..2 + self.site.operand_count).contains(&index) => {
                self.operand_matches(index - 2, value)
            }
            Payload::Pending(slot) => {
                self.finally_regions.get(index) == Some(&(slot.region as usize))
            }
            Payload::ForOf(slot) => self
                .for_of
                .get(index)
                .is_some_and(|site| site.byte_offset == slot.acquire_offset),
            Payload::ForIn(slot) => self
                .for_in
                .get(index)
                .is_some_and(|site| site.byte_offset == slot.acquire_offset),
            Payload::Pattern(pattern) => {
                self.site
                    .active_patterns
                    .get(index)
                    .is_some_and(|site| match pattern {
                        SuspendedPattern::Done { acquire_offset } => {
                            site.may_be_done && site.byte_offset == *acquire_offset
                        }
                        SuspendedPattern::Open(slot) => {
                            site.may_be_open && site.byte_offset == slot.acquire_offset
                        }
                    })
            }
            Payload::Reference(reference) => {
                self.site.binding_references.get(index).is_some_and(|site| {
                    site.byte_offset == reference.resolve_offset
                        && (matches!(reference.base, ReferenceBase::Scope(_))
                            || site.explicit_scope.is_none())
                })
            }
            Payload::Spread(slot) => self
                .site
                .active_spreads
                .get(index)
                .is_some_and(|site| site.byte_offset == slot.begin_offset),
            Payload::Literal(slot) => {
                self.site
                    .active_object_literals
                    .get(index)
                    .is_some_and(|site| {
                        site.byte_offset == slot.begin_offset
                            && site.operand == slot.operand as usize
                    })
            }
            Payload::Value(..) => true,
        }
    }

    fn scope_matches(&self, captures: &[ObjectId], index: usize, scope: Option<ObjectId>) -> bool {
        let Some(local) = index.checked_sub(captures.len() + 1) else {
            return scope.is_some()
                && captures
                    .get(index)
                    .is_none_or(|capture| scope == Some(*capture));
        };
        let entry = self.site.scope_entries[local];
        let occupied = match self.function.ops.get(entry) {
            Some(Op::EnterScope(bindings) | Op::InstantiateBody(bindings, ..)) => {
                !bindings.is_empty()
            }
            Some(Op::CatchEntry(_)) => true,
            None if entry == self.function.ops.len() + 1
                && self
                    .function
                    .formals
                    .is_some_and(|layout| layout.contains_expression) =>
            {
                true
            }
            _ => return false,
        };
        scope.is_some() == occupied
    }

    fn operand_matches(&self, index: usize, value: &Value) -> bool {
        (!self.strings.contains(&index) || matches!(value, Value::String(_)))
            && self.patterns.get(&index).is_none_or(|kind| match kind {
                PatternOperandKind::CheckedSource => {
                    !matches!(value, Value::Undefined | Value::Null)
                }
                PatternOperandKind::PropertyKey => {
                    matches!(value, Value::String(_) | Value::Symbol(_))
                }
            })
            && self
                .expressions
                .get(&index)
                .is_none_or(|kind| continuation::check_expression_operand(*kind, value).is_ok())
    }
}

#[derive(Default)]
struct BuilderPoints {
    header: Option<(usize, SpreadHeader)>,
    callee: Option<(usize, usize)>,
    receiver: Option<(usize, usize)>,
    entries: HashMap<u32, (usize, u32, usize)>,
}

impl BuilderPoints {
    fn select(
        &self,
        link: &SuspendedSpread,
        slot: &InventorySlot,
        kind: SpreadKind,
        unresolved: &mut [bool],
    ) -> Option<(usize, SpreadHeader, Vec<usize>)> {
        let (point, header) = self.header?;
        if header.owner
            != (SpreadOwner::Suspended {
                frame: slot.frame.0,
                slot: slot.index,
            })
            || header.begin != link.begin_offset
            || header.kind != kind
        {
            return None;
        }
        let mut members = Vec::new();
        let mut bytes = 0u64;
        let mut complete = self.entries.len() == header.entries as usize;
        for (fixed, expected) in [
            (
                self.callee,
                matches!(kind, SpreadKind::Call | SpreadKind::Construct),
            ),
            (self.receiver, kind == SpreadKind::Call),
        ] {
            complete &= fixed.is_some() == expected;
            if let (Some((point, width)), true) = (fixed, expected) {
                members.push(point);
                bytes += width as u64;
            }
        }
        for (&dense, &(point, logical, width)) in &self.entries {
            let valid = dense < header.entries
                && logical < header.next
                && (kind == SpreadKind::Array || dense == logical)
                && (dense == 0
                    || self
                        .entries
                        .get(&(dense - 1))
                        .is_none_or(|(_, prior, _)| *prior < logical))
                && (dense + 1 == header.entries
                    || self
                        .entries
                        .get(&(dense + 1))
                        .is_none_or(|(_, next, _)| logical < *next));
            complete &= valid;
            if valid {
                members.push(point);
                bytes += width as u64;
            }
        }
        unresolved[point] = !complete || bytes != u64::from(header.bytes);
        Some((point, header, members))
    }
}

pub(super) fn select(
    roles: &[InventoryPoint<'_>],
    frame_headers: &HashMap<u64, usize>,
    frame_slots: &HashMap<u64, Vec<usize>>,
    verified: &HashMap<u64, (&AwaitSite, &[ObjectId], &Function)>,
    unresolved: &mut [bool],
    objects: &HashMap<ObjectId, ObjectKind>,
    value_exists: impl Fn(&PointEdge) -> bool,
) -> HashMap<usize, Vec<usize>> {
    let mut selected = HashMap::new();
    let mut builders = HashMap::<u64, BuilderPoints>::new();
    let mut owners = HashMap::new();
    let mut sealed = HashSet::new();
    let mut spread_floor = 0;
    let mut arrow_receivers = HashMap::new();
    for (point, (key, role, details)) in roles.iter().enumerate() {
        if let Some((callee, receiver)) = &details.arrow_receiver {
            arrow_receivers.insert(*callee, receiver);
        }
        if let PointRole::SpreadAllocationFloor(floor) = role {
            spread_floor = *floor;
        }
        if let Some(companion) = &details.frame_companion {
            match *companion {
                Companion::LiteralOwner(target, owner) => {
                    owners.insert(target, (point, owner));
                }
                Companion::Builder(id, header) => {
                    builders.entry(id).or_default().header = Some((point, header));
                }
                Companion::Callee(id, _, width) => {
                    builders.entry(id).or_default().callee = Some((point, width));
                }
                Companion::Receiver(id, _, width) => {
                    builders.entry(id).or_default().receiver = Some((point, width));
                }
                Companion::Entry(id, dense, logical, _, width) => {
                    builders
                        .entry(id)
                        .or_default()
                        .entries
                        .insert(dense, (point, logical, width));
                }
            }
        }
        if key.space == Space::Heap {
            if let [crate::heap::property::EXTENSIBILITY_PREFIX, id @ ..] = key.key.as_slice() {
                if let Ok(id) = ObjectId::read(id) {
                    sealed.insert(id);
                }
            }
        }
    }

    let mut enumeration_links = HashSet::new();
    let mut by_site = HashMap::new();
    for (&frame, &header) in frame_headers {
        let Some(FrameRecord::Header { layout, .. }) = &roles[header].2.frame else {
            unreachable!("frame header index");
        };
        let Some(&(site, captures, function)) = verified.get(&frame) else {
            unresolved[header] = true;
            continue;
        };
        let selectors = by_site
            .entry((layout.artifact, layout.function, layout.offset))
            .or_insert_with(|| Selectors::new(site, function));
        let site_layout = selectors.layout(*layout, captures);
        let points = frame_slots.get(&frame).map_or(&[][..], Vec::as_slice);
        let candidates: Vec<_> = points
            .iter()
            .copied()
            .filter(|&point| {
                let slot = get_slot(roles, point);
                fits_layout(slot, layout)
                    && fits_layout(slot, &site_layout)
                    && selectors.matches(slot)
            })
            .collect();
        let mut operands = HashMap::new();
        let mut scopes = HashMap::<ObjectId, usize>::new();
        let mut pending = HashMap::new();
        let mut verified_scope_slots = HashMap::new();
        let mut occupied_scopes = HashSet::new();
        let mut saved_completions = HashSet::new();
        for &point in &candidates {
            let slot = get_slot(roles, point);
            match &slot.payload {
                Payload::Value(_, value) if (2..2 + layout.operand_count).contains(&slot.index) => {
                    operands.insert(slot.index - 2, value);
                }
                Payload::Scope(Some(scope)) => {
                    *scopes.entry(*scope).or_default() += 1;
                    if selectors.scope_matches(captures, slot.index as usize, Some(*scope)) {
                        occupied_scopes.insert(*scope);
                        if let Some(local) = (slot.index as usize).checked_sub(captures.len() + 1) {
                            verified_scope_slots.insert(site.scope_entries[local], *scope);
                        }
                    }
                }
                Payload::Value(AsyncSlotEncoding::PresentOptional, _)
                    if slot.index >= 2 + layout.operand_count =>
                {
                    saved_completions.insert((slot.index - 2 - layout.operand_count) as usize);
                }
                Payload::Pending(pending_slot) => {
                    pending.insert(slot.index, pending_slot.signature());
                }
                _ => {}
            }
        }
        let pending_agrees = pending.len() == selectors.finally_regions.len()
            && site.allows_pending(
                &(0..pending.len() as u32)
                    .map(|index| pending[&index])
                    .collect::<Vec<_>>(),
            );
        let mut spread_entries = 0u64;
        let mut spread_bytes = 0u64;
        let mut members = Vec::new();
        for point in candidates {
            let slot = get_slot(roles, point);
            let valid = match &slot.payload {
                Payload::Value(_, receiver) if slot.index == 0 && function.is_arrow => {
                    arrow_receivers.get(&layout.callee).is_some_and(|captured| {
                        match (receiver, *captured) {
                            (Value::Number(left), Value::Number(right)) => {
                                pigiron_object_descriptors::same_number(*left, *right)
                            }
                            _ => receiver == *captured,
                        }
                    })
                }
                Payload::ForIn(_) => {
                    enumeration_links.insert(point);
                    saved_completions
                        .contains(&selectors.for_in[slot.index as usize].completion_depth)
                }
                Payload::ForOf(_) => saved_completions
                    .contains(&selectors.for_of[slot.index as usize].completion_depth),
                Payload::Literal(link) => literal_member(
                    link, slot, &operands, &owners, &sealed, objects,
                )
                .is_some_and(|owner| {
                    selected.insert(point, vec![owner]);
                    unresolved[owner] = false;
                    true
                }),
                Payload::Spread(link) => (link.builder <= spread_floor)
                    .then(|| builders.get(&link.builder))
                    .flatten()
                    .and_then(|builder| {
                        builder.select(
                            link,
                            slot,
                            site.active_spreads[slot.index as usize].kind,
                            unresolved,
                        )
                    })
                    .is_some_and(|(builder, builder_header, members)| {
                        spread_entries += u64::from(builder_header.entries);
                        spread_bytes += u64::from(builder_header.bytes);
                        for &member in &members {
                            unresolved[member] = roles[member]
                                .2
                                .frame_companion
                                .as_ref()
                                .and_then(Companion::edge)
                                .is_some_and(|edge| !value_exists(edge));
                            unresolved[builder] |= unresolved[member];
                        }
                        selected.insert(point, vec![builder]);
                        selected.insert(builder, members);
                        !unresolved[builder]
                    }),
                Payload::Scope(scope) => {
                    selectors.scope_matches(captures, slot.index as usize, *scope)
                        && scope.is_none_or(|scope| {
                            objects.get(&scope) == Some(&ObjectKind::Ordinary)
                                && scopes.get(&scope) == Some(&1)
                        })
                }
                Payload::Pending(_) => pending_agrees,
                Payload::Reference(reference) => match reference.base {
                    ReferenceBase::Scope(scope) => {
                        scopes.get(&scope) == Some(&1)
                            && occupied_scopes.contains(&scope)
                            && objects.get(&scope) == Some(&ObjectKind::Ordinary)
                            && site.binding_references[slot.index as usize]
                                .explicit_scope
                                .is_none_or(|opener| {
                                    verified_scope_slots.get(&opener) == Some(&scope)
                                })
                    }
                    _ => true,
                },
                _ => true,
            };
            unresolved[point] = !valid || slot_edges(slot).any(|edge| !value_exists(&edge));
            members.push(point);
        }
        unresolved[header] |= members.len() != points.len()
            || members.len() != expected_count(layout)
            || members.len() != expected_count(&site_layout)
            || spread_entries > u64::from(MAX_SPREAD_TOTAL_ENTRIES)
            || spread_bytes > u64::from(MAX_SPREAD_TOTAL_BYTES)
            || !pending_agrees;
        selected.insert(header, members);
    }

    selected.extend(enumerations::select(
        roles,
        &enumeration_links,
        unresolved,
        value_exists,
    ));
    for &header in frame_headers.values() {
        if let Some(members) = selected.get(&header) {
            unresolved[header] |= members.iter().any(|&point| unresolved[point]);
        }
    }
    selected
}

fn get_slot<'a>(roles: &'a [InventoryPoint<'_>], point: usize) -> &'a InventorySlot {
    let Some(FrameRecord::Slot(slot)) = &roles[point].2.frame else {
        unreachable!("frame slot index");
    };
    slot
}

fn literal_member(
    link: &SuspendedObjectLiteral,
    slot: &InventorySlot,
    operands: &HashMap<u32, &Value>,
    owners: &HashMap<ObjectId, (usize, ObjectLiteralOwner)>,
    sealed: &HashSet<ObjectId>,
    objects: &HashMap<ObjectId, ObjectKind>,
) -> Option<usize> {
    let &(point, owner) = owners.get(&link.target)?;
    (owner
        == (ObjectLiteralOwner {
            frame: slot.frame,
            slot: slot.index,
        })
        && operands.get(&link.operand) == Some(&&Value::Object(link.target))
        && objects.get(&link.target) == Some(&ObjectKind::Ordinary)
        && !sealed.contains(&link.target))
    .then_some(point)
}
