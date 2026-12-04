//! Differential test driver. This only computes membership in a fixture's
//! projected graph. No frozen store proof or negative evidence escapes it.
use std::{
    collections::{BTreeMap, BTreeSet},
    num::NonZeroU64,
};

use pigiron_ephemeron_mark::{Progress, ADVANCING_BUDGET};

use super::{
    local_references,
    marker::{GraphBuilder, Probe},
    problem, Budget, FinalizationInventorySource, InventoryCursor, InventoryResult, LocalFact,
    LocalNode, PointKey, StoreError, StoreErrorKind,
};
use crate::heap::finalization_reachability::{
    aggregate_relationships as aggregate,
    async_from_sync::joined as bridge,
    async_relationships, async_sites, authority, binary_relationships as binary,
    class_relationships as classes, closure_relationships as closures, collections, decode_point,
    drain_relationships as drain, finally, generator_relationships as generators,
    iterator_relationships as iterators, promise_relationships, proxy_relationships as proxies,
    references::finally_edges,
    relationships::{Image, Joined},
    templates, verified_slots,
};
use crate::{
    compiler::{ScriptProfile, ScriptProgram},
    program_wire::{code_key, load_for_profile, MAX_BYTES},
    store::Space,
};
use LocalNode::Object;

// Keep predecessors of selected points, not copies of programs or RegExp
// source text. Only a fully traversed, still-borrowed fixture uses this index.
type ProbeIndex = BTreeMap<PointKey, Option<InventoryCursor>>;

fn reread(
    source: &impl FinalizationInventorySource,
    grant: Budget,
    index: &ProbeIndex,
    key: &PointKey,
    max: usize,
) -> Result<Option<Vec<u8>>, StoreError> {
    let Some(preceding) = index.get(key) else {
        return Ok(None);
    };
    let read = source.next_point(preceding.as_ref(), grant);
    assert!(read.work.record_operations <= grant.record_operations);
    assert!(read.work.logical_bytes <= grant.logical_bytes);
    let InventoryResult::Point { cursor, value } = read.outcome? else {
        return Err(corrupt("unavailable indexed fixture point"));
    };
    if cursor.key() != key || value.len() > max {
        return Err(corrupt("wrong indexed fixture address or width"));
    }
    Ok(Some(value))
}

fn read_code(
    source: &impl FinalizationInventorySource,
    grant: Budget,
    index: &ProbeIndex,
    artifact: [u8; 32],
) -> Result<ScriptProgram, StoreError> {
    let value = reread(source, grant, index, &code_key(&artifact), MAX_BYTES)?
        .ok_or_else(|| corrupt("missing suspension Code"))?;
    let program = load_for_profile(&value, ScriptProfile::FinalizationRegistry68)
        .map_err(|_| corrupt("invalid suspension Code"))?;
    if program.identity() != Some(artifact) {
        return Err(corrupt("wrong suspension Code identity"));
    }
    Ok(program)
}

// Consecutive plan and segment obligations may share their exact Code.
// Limit retained decoded programs to one for this still-borrowed source.
fn cached_code<'a>(
    cache: &'a mut Option<ScriptProgram>,
    source: &impl FinalizationInventorySource,
    grant: Budget,
    index: &ProbeIndex,
    artifact: [u8; 32],
) -> Result<&'a ScriptProgram, StoreError> {
    if cache.as_ref().and_then(ScriptProgram::identity) != Some(artifact) {
        *cache = Some(read_code(source, grant, index, artifact)?);
    }
    cache
        .as_ref()
        .ok_or_else(|| corrupt("missing verified Code"))
}

#[derive(Default)]
struct Fixture {
    weak: Image,
    authority: authority::Image,
    generators: generators::Image,
    binary: binary::Image,
    templates: templates::Image,
    proxies: proxies::Image,
    closures: closures::Image,
    classes: classes::Image,
    iterators: iterators::Image,
    frames: async_relationships::Image,
    slot_contexts: BTreeMap<u64, verified_slots::Context>,
    sites: async_sites::Image,
    scheduler: promise_relationships::Image,
    external_ids: BTreeSet<u64>,
    bridge: bridge::Image,
    aggregate: aggregate::Image,
    drains: drain::Image,
    finally: finally::Image,
    graph: GraphBuilder,
    cells: BTreeMap<NonZeroU64, (LocalNode, LocalNode)>,
    collections: collections::Image,
}

fn corrupt(reason: &'static str) -> StoreError {
    problem(StoreErrorKind::Corrupt, reason)
}

impl Fixture {
    fn claim_scheduler_id(&mut self, id: u64) -> Result<(), StoreError> {
        self.scheduler.require_external_identity(id)?;
        if !self.external_ids.insert(id) {
            return Err(corrupt("scheduler identity shared across owner families"));
        }
        Ok(())
    }

    fn node(&mut self, node: LocalNode) -> Result<(), StoreError> {
        match node {
            LocalNode::Intrinsic(_) | LocalNode::WellKnownSymbol(_) => self.graph.add_root(node),
            _ => self.graph.add_node(node),
        }
    }

    fn edge(&mut self, owner: LocalNode, target: LocalNode) -> Result<(), StoreError> {
        self.node(owner)?;
        self.node(target)?;
        self.graph.add_strong(owner, target)
    }

    fn observe(&mut self, key: &PointKey, value: &[u8]) -> Result<(), StoreError> {
        let adapter_point = self.bridge.observe(key, value)?;
        let drain_point = self.drains.observe(key, value)?;
        if key.space == Space::Heap
            && key.key.first() == Some(&1)
            && matches!(
                value.first(),
                Some(
                    &crate::heap::async_from_sync::OBJECT_TAG
                        | &crate::heap::async_generators::HANDLER_TAG
                )
            )
        {
            let Some(facts) = local_references(key, value)? else {
                return Err(corrupt("unknown internal handler header"));
            };
            let [LocalFact::InternalHandlerHeader { owner, generator }] = facts.as_slice() else {
                return Err(corrupt("wrong internal handler role"));
            };
            if *generator != drain_point || *generator == adapter_point {
                return Err(corrupt("wrong internal handler owner"));
            }
            return self.node(LocalNode::InternalHandler(*owner));
        }
        self.authority.observe(key, value)?;
        self.scheduler.observe(key, value)?;
        self.frames.observe(key, value)?;
        self.generators.observe(key, value)?;
        self.sites.observe(key, value)?;
        let closure_point = self.closures.observe(key, value)?;
        let class_point = self.classes.observe(key, value)?;
        let iterator_point = self.iterators.observe(key, value)?;
        let binary_point = self.binary.observe(key, value)?;
        let proxy_point = self.proxies.observe(key, value)?;
        let template_point = self.templates.observe(key, value)?;
        let aggregate_point = self.aggregate.observe(key, value)?;
        let finally_point = self.finally.observe(key, value)?;
        if drain_point
            || aggregate_point
            || class_point
            || closure_point
            || iterator_point
            || binary_point
            || proxy_point
            || template_point
        {
            return Ok(());
        }
        if adapter_point {
            // Both ordinary adapted slots and private captures emit their
            // edges at the bridge join, after checking their owner.
            return Ok(());
        }
        if finally_point && key.space == Space::Execution {
            // Only a verified branded owner may emit capture edges.
            return Ok(());
        }
        if let Some(role) = decode_point(key, value)? {
            self.weak.insert(role)?;
            return Ok(());
        }
        if self.collections.observe(key, value)? {
            return Ok(());
        }
        let facts = local_references(key, value)?.ok_or_else(|| {
            problem(
                StoreErrorKind::UnsupportedFormat,
                format!("unclassified fixture key {key:?}"),
            )
        })?;
        for fact in facts {
            match fact {
                LocalFact::Root(node) => self.graph.add_root(node)?,
                LocalFact::Strong(from, to) => self.edge(from, to)?,
                LocalFact::Collection { .. }
                | LocalFact::Entry { .. }
                | LocalFact::WeakMap { .. }
                | LocalFact::WeakSet { .. }
                | LocalFact::Registration { .. }
                | LocalFact::Held { .. } => {
                    return Err(corrupt("relationship bypassed join"));
                }
                LocalFact::InternalHandlerHeader { .. } => {
                    return Err(corrupt("unclaimed private handler"))
                }
                LocalFact::GeneratorSlot { .. }
                | LocalFact::GeneratorLiteralOwner { .. }
                | LocalFact::GeneratorDelegate { .. }
                | LocalFact::GeneratorIteratorClose { .. }
                | LocalFact::AdaptedIterator { .. }
                | LocalFact::AsyncSlot { .. }
                | LocalFact::AsyncIteratorClose { .. }
                | LocalFact::AsyncLiteralOwner { .. }
                | LocalFact::Allocation(..)
                | LocalFact::BigIntData(_)
                | LocalFact::BufferPage { .. }
                | LocalFact::SymbolMetadata { .. }
                | LocalFact::SymbolText { .. } => {}
            }
        }
        Ok(())
    }

    fn join(&mut self, joined: Joined) -> Result<(), StoreError> {
        match joined {
            Joined::Registry {
                owner,
                realm,
                callback,
            } => {
                self.edge(Object(owner), LocalNode::Compartment(realm))?;
                self.edge(Object(owner), callback)?;
            }
            Joined::Cell {
                owner,
                cell,
                target,
                token,
                held,
            } => {
                self.node(target)?;
                if let Some(token) = token {
                    self.node(token)?;
                }
                if let Some(held) = held {
                    self.edge(Object(owner), held)?;
                }
                self.cells.insert(cell, (Object(owner), target));
            }
            Joined::WeakMap { owner, key, value } => {
                self.node(key)?;
                if let Some(value) = value {
                    self.node(value)?;
                    self.graph.add_ephemeron(Object(owner), key, value)?;
                }
            }
            Joined::WeakSet { key, .. } => self.node(key)?,
            Joined::Owner { owner, .. } => self.node(Object(owner))?,
            Joined::CellAllocationFloor(_) => {}
        }
        Ok(())
    }
}

// A phase cursor is exclusive to the owning verification. Later phases
// consume obligations staged by earlier ones. Any error drops the fixture.
#[derive(Clone, Debug, Eq, PartialEq)]
enum Phase {
    Authority(Option<authority::Key>),
    Weak(Option<crate::heap::finalization_reachability::relationships::Key>),
    Collections(Option<collections::Key>),
    Scheduler(Option<promise_relationships::Key>),
    Bridge(Option<bridge::Key>),
    Aggregate(Option<aggregate::Key>),
    Drains(Option<drain::Key>),
    Finally(Option<crate::heap::ObjectId>),
    Frames(Option<async_relationships::Key>),
    Classes(Option<classes::Key>),
    ClassPlan(classes::Key, classes::PlanCursor),
    Closures(Option<closures::Key>),
    Iterators(Option<iterators::Key>),
    Binary(Option<binary::Key>),
    Proxies(Option<proxies::Key>),
    Templates(Option<templates::Key>),
    Generators(Option<generators::Key>),
    Complete,
}

struct Verification<'a, S> {
    source: &'a S,
    grant: Budget,
    probes: ProbeIndex,
    current_code: Option<ScriptProgram>,
    image: Fixture,
    phase: Phase,
}

impl<S: FinalizationInventorySource> Verification<'_, S> {
    fn advance(&mut self) -> Result<(), StoreError> {
        self.phase = match self.phase.clone() {
            Phase::Authority(after) => match self.image.authority.next_key(after) {
                Some(index) => {
                    self.check_authority(index)?;
                    Phase::Authority(Some(index))
                }
                None => Phase::Weak(None),
            },
            Phase::Weak(after) => match self.image.weak.next_key(after) {
                Some(key) => {
                    self.check_weak(key)?;
                    Phase::Weak(Some(key))
                }
                None => Phase::Collections(None),
            },
            Phase::Collections(after) => match self.image.collections.next_key(after) {
                Some(index) => {
                    self.check_collections(index)?;
                    Phase::Collections(Some(index))
                }
                None => Phase::Scheduler(None),
            },
            Phase::Scheduler(after) => match self.image.scheduler.next_key(after) {
                Some(index) => {
                    self.check_scheduler(index)?;
                    Phase::Scheduler(Some(index))
                }
                None => Phase::Bridge(None),
            },
            Phase::Bridge(after) => match self.image.bridge.next_key(after) {
                Some(index) => {
                    self.check_bridge(index)?;
                    Phase::Bridge(Some(index))
                }
                None => Phase::Aggregate(None),
            },
            Phase::Aggregate(after) => match self.image.aggregate.next_key(after) {
                Some(index) => {
                    self.check_aggregate(index)?;
                    Phase::Aggregate(Some(index))
                }
                None => Phase::Drains(None),
            },
            Phase::Drains(after) => match self.image.drains.next_key(after) {
                Some(index) => {
                    self.check_drains(index)?;
                    Phase::Drains(Some(index))
                }
                None => Phase::Finally(None),
            },
            Phase::Finally(after) => match self.image.finally.next_key(after) {
                Some(owner) => {
                    self.check_finally(owner)?;
                    Phase::Finally(Some(owner))
                }
                None => Phase::Frames(None),
            },
            Phase::Frames(after) => match self.image.frames.next_key(after) {
                Some(index) => {
                    self.check_frames(index)?;
                    Phase::Frames(Some(index))
                }
                None => Phase::Classes(None),
            },
            Phase::Classes(after) => match self.image.classes.next_key(after) {
                Some(index) => {
                    let artifact = self.image.classes.required_code(index)?;
                    let code = cached_code(
                        &mut self.current_code,
                        self.source,
                        self.grant,
                        &self.probes,
                        artifact,
                    )?;
                    let joined = self
                        .image
                        .classes
                        .verify(index, &self.image.authority, code)?;
                    for (from, to) in joined.edges() {
                        self.image.edge(from, to)?;
                    }
                    match joined.plan {
                        Some(plan) => Phase::ClassPlan(index, plan),
                        None => Phase::Classes(Some(index)),
                    }
                }
                None => Phase::Closures(None),
            },
            Phase::ClassPlan(index, plan) => {
                let code = cached_code(
                    &mut self.current_code,
                    self.source,
                    self.grant,
                    &self.probes,
                    plan.artifact,
                )?;
                match self.image.classes.verify_plan_step(plan, code)? {
                    Some(next) => Phase::ClassPlan(index, next),
                    None => Phase::Classes(Some(index)),
                }
            }
            Phase::Closures(after) => match self.image.closures.next_key(after.as_ref()) {
                Some(index) => {
                    let joined = self.image.closures.verify(&index, &self.image.authority)?;
                    if let Some(site) = joined.site {
                        let program = cached_code(
                            &mut self.current_code,
                            self.source,
                            self.grant,
                            &self.probes,
                            site.artifact,
                        )?;
                        let pending = self.image.closures.verify_site(site, program)?;
                        self.image
                            .classes
                            .verify_closure_obligations(site, pending, program)?;
                    }
                    for (from, to) in joined.edges() {
                        self.image.edge(from, to)?;
                    }
                    Phase::Closures(Some(index))
                }
                None => Phase::Iterators(None),
            },
            Phase::Iterators(after) => match self.image.iterators.next_key(after) {
                Some(index) => {
                    match self.image.iterators.verify(index, &self.image.authority)? {
                        iterators::Joined::NoEdges
                        | iterators::Joined::ArrayIterator { receiver: None, .. } => {}
                        iterators::Joined::ArrayIterator {
                            owner,
                            receiver: Some(receiver),
                        } => self.image.edge(Object(owner), receiver)?,
                        iterators::Joined::NeedsRegExpValidation { owner } => {
                            self.image.iterators.verify_regexp(owner, |key, max| {
                                reread(self.source, self.grant, &self.probes, key, max)
                            })?;
                        }
                    }
                    Phase::Iterators(Some(index))
                }
                None => Phase::Binary(None),
            },
            Phase::Binary(after) => match self.image.binary.next_key(after) {
                Some(index) => {
                    match self.image.binary.verify(index)? {
                        binary::Joined::View { owner, buffer } => {
                            self.image.edge(Object(owner), Object(buffer))?
                        }
                        binary::Joined::Buffer { owner, .. } => self.image.node(Object(owner))?,
                        binary::Joined::Page { .. } => {}
                    }
                    Phase::Binary(Some(index))
                }
                None => Phase::Proxies(None),
            },
            Phase::Proxies(after) => match self.image.proxies.next_key(after) {
                Some(index) => {
                    let joined = self.image.proxies.verify(index, &self.image.authority)?;
                    for (from, to) in joined.edges() {
                        self.image.edge(from, to)?;
                    }
                    Phase::Proxies(Some(index))
                }
                None => Phase::Templates(None),
            },
            Phase::Templates(after) => match self.image.templates.next_key(after) {
                Some(index) => {
                    let artifact = index.artifact();
                    let code = cached_code(
                        &mut self.current_code,
                        self.source,
                        self.grant,
                        &self.probes,
                        artifact,
                    )?;
                    let joined = self.image.templates.verify(index, code, |key, max| {
                        reread(self.source, self.grant, &self.probes, key, max)
                    })?;
                    if let templates::Joined::Site {
                        artifact,
                        cooked,
                        raw,
                    } = joined
                    {
                        self.image.graph.add_root(LocalNode::Artifact(artifact))?;
                        self.image.graph.add_root(Object(cooked))?;
                        self.image.edge(Object(cooked), Object(raw))?;
                    }
                    Phase::Templates(Some(index))
                }
                None => {
                    self.current_code = None;
                    Phase::Generators(None)
                }
            },
            Phase::Generators(after) => match self.image.generators.next_key(after) {
                Some(index) => {
                    let program =
                        if let Some(layout) = self.image.generators.required_code(index)? {
                            self.image
                                .authority
                                .require_grant(layout.home.0, layout.artifact)?;
                            Some(read_code(
                                self.source,
                                self.grant,
                                &self.probes,
                                layout.artifact,
                            )?)
                        } else {
                            None
                        };
                    self.image
                        .generators
                        .verify(index, program.as_ref(), &self.image.sites)?;
                    Phase::Generators(Some(index))
                }
                None => Phase::Complete,
            },
            Phase::Complete => Phase::Complete,
        };
        Ok(())
    }

    fn check_authority(&mut self, index: authority::Key) -> Result<(), StoreError> {
        let fixture = &mut self.image;
        fixture.authority.verify(index)?;
        Ok(())
    }

    fn check_weak(
        &mut self,
        key: crate::heap::finalization_reachability::relationships::Key,
    ) -> Result<(), StoreError> {
        let fixture = &mut self.image;
        fixture.join(fixture.weak.verify(key)?)?;
        Ok(())
    }

    fn check_collections(&mut self, index: collections::Key) -> Result<(), StoreError> {
        let fixture = &mut self.image;
        match fixture.collections.verify(index)? {
            collections::Joined::Entry { owner, key, value } => {
                for target in key.into_iter().chain(value) {
                    fixture.edge(Object(owner), target)?;
                }
            }
            collections::Joined::Iterator {
                owner,
                source: Some(source),
            } => {
                fixture.edge(Object(owner), Object(source))?;
            }
            collections::Joined::Iterator { source: None, .. } | collections::Joined::NoEdges => {}
        }
        Ok(())
    }

    fn check_scheduler(&mut self, index: promise_relationships::Key) -> Result<(), StoreError> {
        let fixture = &mut self.image;
        // The test observes these edges on known guest records. The cross-
        // family obligations remain open until their owning adapters join.
        match fixture.scheduler.verify(index)? {
            promise_relationships::Joined::Complete => {}
            promise_relationships::Joined::NeedsScriptGrant { home, artifact } => {
                fixture.authority.require_grant(home, artifact)?;
            }
            promise_relationships::Joined::NeedsContinuation {
                promise,
                index,
                home,
                continuation,
            } => {
                fixture
                    .frames
                    .accept_resume(promise, index, home, continuation)?;
            }
            promise_relationships::Joined::NeedsInternalHandlers {
                promise,
                index,
                fulfilled,
                rejected,
            } => {
                fixture
                    .bridge
                    .accept_internal_handlers(promise, index, fulfilled, rejected)?;
            }
        }
        Ok(())
    }

    fn check_bridge(&mut self, index: bridge::Key) -> Result<(), StoreError> {
        let fixture = &mut self.image;
        match fixture.bridge.verify(index, &fixture.scheduler)? {
            bridge::Joined::NoEdges => {}
            bridge::Joined::NeedsAsyncSlot {
                continuation,
                index,
                iterator,
                next,
                ..
            } => {
                fixture.frames.verify(async_relationships::Key::Slot(
                    continuation,
                    async_relationships::SlotFamily::ForOf,
                    index,
                ))?;
                let from = LocalNode::Continuation(continuation);
                fixture.edge(from, iterator.into())?;
                if let Some(next) = next {
                    fixture.edge(from, next.into())?;
                }
            }
            bridge::Joined::Handler {
                owner,
                home,
                result,
                close_iterator,
                ..
            } => {
                let from = LocalNode::InternalHandler(owner);
                fixture.edge(from, LocalNode::Compartment(home))?;
                fixture.edge(from, LocalNode::PromiseCapability(result))?;
                if let Some(iterator) = close_iterator {
                    fixture.edge(from, iterator.into())?;
                }
            }
            bridge::Joined::NeedsAsyncGeneratorDrain {
                promise,
                index,
                fulfilled,
                rejected,
            } => {
                fixture
                    .drains
                    .accept_drain(promise, index, fulfilled, rejected)?;
            }
        }
        Ok(())
    }

    fn check_aggregate(&mut self, index: aggregate::Key) -> Result<(), StoreError> {
        let fixture = &mut self.image;
        if let aggregate::Key::Aggregate(id) = index {
            fixture.claim_scheduler_id(id)?;
        }
        let joined = fixture
            .aggregate
            .verify(index, &fixture.authority, &fixture.scheduler)?;
        for (from, to) in joined.edges() {
            fixture.edge(from, to)?;
        }
        Ok(())
    }

    fn check_drains(&mut self, index: drain::Key) -> Result<(), StoreError> {
        let fixture = &mut self.image;
        match fixture.drains.verify(index, &fixture.scheduler)? {
            drain::Joined::NoEdges => {}
            drain::Joined::Generator { generator, home } => {
                fixture.authority.require_compartment(home)?;
                fixture.edge(Object(generator), LocalNode::Compartment(home))?;
            }
            drain::Joined::Drain {
                token,
                generator,
                home,
                fulfilled,
                rejected,
                ..
            } => {
                fixture.authority.require_compartment(home)?;
                fixture.claim_scheduler_id(token)?;
                let owner = LocalNode::AsyncGeneratorDrain(token);
                fixture.edge(Object(generator), owner)?;
                fixture.edge(owner, Object(generator))?;
                fixture.edge(owner, LocalNode::Compartment(home))?;
                for handler in [fulfilled, rejected] {
                    fixture.edge(LocalNode::InternalHandler(handler), owner)?;
                }
            }
            drain::Joined::Request {
                generator,
                capability,
                value,
                ordinal,
                kind,
            } => {
                fixture
                    .generators
                    .accept_request(generator, ordinal, kind)?;
                fixture.edge(Object(generator), LocalNode::PromiseCapability(capability))?;
                if let Some(value) = value {
                    fixture.edge(Object(generator), value.into())?;
                }
            }
            drain::Joined::NeedsActivation {
                generator,
                activation,
            } => {
                fixture.claim_scheduler_id(activation)?;
                fixture
                    .generators
                    .accept_activation(generator, activation)?;
                fixture.edge(Object(generator), LocalNode::Continuation(activation))?;
            }
        }
        Ok(())
    }

    fn check_finally(&mut self, owner: crate::heap::ObjectId) -> Result<(), StoreError> {
        let fixture = &mut self.image;
        let capture = fixture
            .finally
            .verify(owner, &fixture.authority, |id, usage| {
                fixture
                    .scheduler
                    .require_capture_value(id, matches!(usage, finally::CaptureUse::Callable))
            })?;
        for (from, to) in finally_edges(capture) {
            fixture.edge(from, to)?;
        }
        Ok(())
    }

    fn check_frames(&mut self, index: async_relationships::Key) -> Result<(), StoreError> {
        let fixture = &mut self.image;
        if let async_relationships::Key::Slot(id, family, slot) = index {
            let candidate = fixture
                .frames
                .candidate(id, family, slot)
                .ok_or_else(|| corrupt("missing ordinary async candidate"))?;
            let context = fixture
                .slot_contexts
                .get(&id)
                .ok_or_else(|| corrupt("unverified ordinary async slot owner"))?;
            context.verify(slot, candidate)?;
        }
        match fixture.frames.verify(index)? {
            async_relationships::Joined::NoEdges => {}
            async_relationships::Joined::NeedsSite {
                header,
                continuation,
            } => {
                fixture.claim_scheduler_id(continuation)?;
                let home = header.home.0;
                fixture
                    .scheduler
                    .require_open_result(header.result.0, home)?;
                if fixture.authority.require_compartment(home)? != header.global {
                    return Err(corrupt("wrong suspended function global"));
                }
                let code = fixture.authority.require_grant(home, header.artifact)?;
                let program = read_code(self.source, self.grant, &self.probes, header.artifact)?;
                if program.source_digest() != Some(code.source) {
                    return Err(corrupt("wrong suspension Code source"));
                }
                let verified = fixture.sites.verify(continuation, header, &program)?;
                let context = fixture.frames.context(
                    continuation,
                    &verified.site,
                    &program,
                    verified.captured_scopes,
                )?;
                if fixture
                    .slot_contexts
                    .insert(continuation, context)
                    .is_some()
                {
                    return Err(corrupt("duplicate ordinary async slot context"));
                }
            }
            async_relationships::Joined::NeedsAsyncGeneratorOwner {
                promise,
                index,
                home,
                continuation,
            } => {
                fixture
                    .generators
                    .accept_resume(continuation, promise, index, home)?;
            }
        }
        Ok(())
    }
}

/// Read a known small guest fixture. Only source reads and marker steps have
/// grants here. Construction is test setup and has no production work budget.
pub(crate) fn witnesses(
    source: &impl FinalizationInventorySource,
    grant: Budget,
) -> Result<Vec<(bool, bool)>, StoreError> {
    let mut fixture = Fixture::default();
    let mut probes = ProbeIndex::new();
    let mut cursor = None;
    loop {
        let read = source.next_point(cursor.as_ref(), grant);
        assert!(read.work.record_operations <= grant.record_operations);
        assert!(read.work.logical_bytes <= grant.logical_bytes);
        match read.outcome? {
            InventoryResult::Point {
                cursor: next,
                value,
            } => {
                fixture.observe(next.key(), &value)?;
                if (next.key().space == Space::Code
                    || fixture.iterators.regexp_probe_candidate(next.key())
                    || fixture.templates.probe_candidate(next.key()))
                    && probes.insert(next.key().clone(), cursor.take()).is_some()
                {
                    return Err(corrupt("duplicate indexed fixture address"));
                }
                cursor = Some(next);
            }
            InventoryResult::Exhausted => break,
            InventoryResult::Deferred => panic!("fixture exceeds its read grant"),
        }
    }
    let mut verification = Verification {
        source,
        grant,
        probes,
        current_code: None,
        image: fixture,
        phase: Phase::Authority(None),
    };
    while verification.phase != Phase::Complete {
        let before = verification.phase.clone();
        verification.advance()?;
        assert_ne!(verification.phase, before);
    }
    let fixture = verification.image;
    let graph = fixture.graph.freeze();
    let mut marker = graph.start();
    assert_eq!(
        marker.step(Budget::default()).progress.unwrap(),
        Progress::Deferred
    );
    for &(owner, target) in fixture.cells.values() {
        for node in [owner, target] {
            assert_eq!(
                marker.probe(node, ADVANCING_BUDGET).outcome,
                Probe::Incomplete
            );
        }
    }
    loop {
        let step = marker.step(ADVANCING_BUDGET);
        assert!(step.work.record_operations <= ADVANCING_BUDGET.record_operations);
        assert!(step.work.logical_bytes <= ADVANCING_BUDGET.logical_bytes);
        match step.progress.unwrap() {
            Progress::Deferred => panic!("advancing grant deferred"),
            Progress::More => (),
            Progress::Complete => break,
        }
    }
    let probe = |node| match marker.probe(node, ADVANCING_BUDGET).outcome {
        Probe::Marked => true,
        Probe::Unmarked => false,
        other => panic!("no diagnostic membership for {node:?}: {other:?}"),
    };
    Ok(fixture
        .cells
        .values()
        .map(|&(owner, target)| (probe(owner), probe(target)))
        .collect())
}

#[test]
fn an_unknown_address_never_becomes_an_empty_edge_list() {
    let key = PointKey {
        space: crate::store::Space::Execution,
        key: b"unknown-saved-value/".to_vec(),
    };
    let mut fixture = Fixture::default();
    assert_eq!(
        fixture.observe(&key, &[0]).unwrap_err().kind,
        StoreErrorKind::UnsupportedFormat
    );
}

#[test]
fn an_issued_scheduler_id_cannot_be_reused_for_another_record_family() {
    let mut fixture = Fixture::default();
    let key = crate::heap::promise::allocation_key();
    fixture.observe(&key, &2u64.to_be_bytes()).unwrap();
    fixture.claim_scheduler_id(1).unwrap();
    assert_eq!(
        fixture.claim_scheduler_id(1).unwrap_err().kind,
        StoreErrorKind::Corrupt
    );
    assert_eq!(
        fixture.claim_scheduler_id(3).unwrap_err().kind,
        StoreErrorKind::Corrupt
    );
    fixture.claim_scheduler_id(2).unwrap();
}
