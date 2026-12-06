//! Bounded traversal of the native registration relationships supported by this
//! projection. Only a positive path report is exposed. This module cannot
//! authenticate absence, edit the writer or dispatch a cleanup job.
mod projection;
#[cfg(any(test, feature = "native-finalization"))]
pub(crate) use projection::prepare_collection;
mod weak_paths;
use projection::Reads;
pub use projection::{PathEvidence, Projection, ProjectionProgress};
use std::collections::{BTreeMap, BTreeSet};
pub use weak_paths::{PathCounts, WeakReferenceCounts};

use super::{
    corrupt,
    marker::{self, GraphBuilder, WeakLocator},
    problem, InventoryDirectory, LocalFact, LocalNode, LookupProgress, PointKey, StoreError,
    StoreErrorKind,
};
use crate::heap::finalization_reachability::{
    aggregate_relationships as aggregate,
    async_from_sync::joined as bridge,
    async_relationships, async_sites, authority, binary_relationships as binary,
    class_relationships::{self as classes, parked},
    closure_relationships as closures, collections, decode_point, drain_relationships as drain,
    enumerations::joined as enumerations,
    finally, generator_relationships as generators, iterator_relationships as iterators,
    promise_relationships, property_relationships as properties, proxy_relationships as proxies,
    references::{finally_edges, local_references_for},
    relationships::{Image, Joined},
    scalar_relationships as scalars,
    spreads::joined as spreads,
    templates, verified_slots, Identity, RegistrationProfile,
};
use crate::store::finalization_eligibility::{history::HistoryView, Order};
use crate::{
    compiler::ScriptProgram,
    program_wire::{code_key, load_for_profile, MAX_BYTES},
    store::Space,
};
use LocalNode::Object;

fn reread(
    directory: &InventoryDirectory<'_>,
    grant: &Reads,
    key: &PointKey,
    max: usize,
) -> Result<Option<Vec<u8>>, StoreError> {
    let max =
        u64::try_from(max).map_err(|_| corrupt("projection point width cannot be represented"))?;
    let read = grant.lookup(directory, key, max)?;
    match read.outcome? {
        LookupProgress::Point(value) => Ok(Some(value)),
        LookupProgress::Absent => Ok(None),
        LookupProgress::Incomplete => Err(corrupt("projection directory lookup before exhaustion")),
        LookupProgress::Deferred => Err(corrupt(
            "directory lookup exceeded reserved projection bound",
        )),
        LookupProgress::TooWide { .. } => {
            Err(corrupt("indexed projection point exceeds its width bound"))
        }
    }
}

struct VerifiedCode {
    program: ScriptProgram,
    width: u64,
}

fn read_code(
    directory: &InventoryDirectory<'_>,
    grant: &Reads,
    artifact: [u8; 32],
) -> Result<VerifiedCode, StoreError> {
    let value = reread(directory, grant, &code_key(&artifact), MAX_BYTES)?
        .ok_or_else(|| corrupt("missing suspension Code"))?;
    let program = load_for_profile(&value, directory.registration_profile().script())
        .map_err(|_| corrupt("invalid suspension Code"))?;
    if program.identity() != Some(artifact) {
        return Err(corrupt("wrong suspension Code identity"));
    }
    Ok(VerifiedCode {
        program,
        width: value.len() as u64,
    })
}

// Consecutive plan and segment obligations may share their exact Code.
// Limit retained decoded programs to one for this still-borrowed source.
fn cached_code<'a>(
    cache: &'a mut Option<VerifiedCode>,
    directory: &InventoryDirectory<'_>,
    grant: &Reads,
    artifact: [u8; 32],
) -> Result<&'a ScriptProgram, StoreError> {
    if let Some(hit) = cache.as_ref().filter(|hit| {
        hit.program.profile() == directory.registration_profile().script()
            && hit.program.identity() == Some(artifact)
    }) {
        // A verified cache hit discharges the same logical point and payload
        // as a cold reread. No private I/O grant is consumed by a hit.
        grant.fuel.unit()?;
        grant.fuel.payload(hit.width)?;
    } else {
        *cache = Some(read_code(directory, grant, artifact)?);
    }
    cache
        .as_ref()
        .map(|hit| &hit.program)
        .ok_or_else(|| corrupt("missing verified Code"))
}

struct ProjectionImage {
    profile: RegistrationProfile,
    weak: Image,
    authority: authority::Image,
    generators: generators::Image,
    binary: binary::Image,
    templates: templates::Image,
    proxies: proxies::Image,
    closures: closures::Image,
    classes: classes::Image,
    parked: parked::Image,
    iterators: iterators::Image,
    scalars: scalars::Image,
    spreads: spreads::Image,
    enumerations: enumerations::Image,
    properties: properties::Image,
    prototypes: properties::PrototypeWalk,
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
    locator_count: u64,
    max_name_width: u64,
    #[cfg(all(test, feature = "native-sqlite"))]
    cells: BTreeMap<std::num::NonZeroU64, (LocalNode, LocalNode)>,
    collections: collections::Image,
}

impl ProjectionImage {
    fn new(graph: GraphBuilder, profile: RegistrationProfile) -> Self {
        Self {
            profile,
            weak: Default::default(),
            authority: authority::Image::for_profile(profile),
            generators: Default::default(),
            binary: Default::default(),
            templates: templates::Image::for_profile(profile),
            proxies: Default::default(),
            closures: closures::Image::for_profile(profile),
            classes: classes::Image::for_profile(profile),
            parked: Default::default(),
            iterators: Default::default(),
            scalars: Default::default(),
            spreads: Default::default(),
            enumerations: Default::default(),
            properties: Default::default(),
            prototypes: Default::default(),
            frames: Default::default(),
            slot_contexts: Default::default(),
            sites: async_sites::Image::for_profile(profile),
            scheduler: Default::default(),
            external_ids: Default::default(),
            bridge: Default::default(),
            aggregate: Default::default(),
            drains: Default::default(),
            finally: Default::default(),
            graph,
            locator_count: 0,
            max_name_width: 0,
            #[cfg(all(test, feature = "native-sqlite"))]
            cells: Default::default(),
            collections: Default::default(),
        }
    }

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

    fn check_collections(&mut self, index: collections::Key) -> Result<(), StoreError> {
        match self.collections.verify(index)? {
            collections::Joined::Entry { owner, key, value } => {
                for target in key.into_iter().chain(value) {
                    self.require_guest_value(target)?;
                    self.edge(Object(owner), target)?;
                }
            }
            collections::Joined::Iterator {
                owner,
                source: Some(source),
            } => {
                self.edge(Object(owner), Object(source))?;
            }
            collections::Joined::Iterator { source: None, .. } | collections::Joined::NoEdges => {}
        }
        Ok(())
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
            let Some(facts) = local_references_for(self.profile, key, value)? else {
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
        self.spreads.observe(key, value)?;
        self.enumerations.observe(key, value)?;
        let property_point = self.properties.observe(key, value)?;
        let scalar_point = self.scalars.observe(key, value)?;
        let closure_point = self.closures.observe(key, value)?;
        let class_point = self.parked.observe(key, value)? || self.classes.observe(key, value)?;
        let iterator_point = self.iterators.observe(key, value)?;
        let binary_point = self.binary.observe(key, value)?;
        let proxy_point = self.proxies.observe(key, value)?;
        let template_point = self.templates.observe(key, value)?;
        let aggregate_point = self.aggregate.observe(key, value)?;
        let finally_point = self.finally.observe(key, value)?;
        if drain_point
            || aggregate_point
            || property_point
            || class_point
            || scalar_point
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
        let facts = local_references_for(self.profile, key, value)?.ok_or_else(|| {
            problem(
                StoreErrorKind::UnsupportedFormat,
                format!("unclassified projection key {key:?}"),
            )
        })?;
        for fact in facts {
            match fact {
                LocalFact::Root(node) => self.graph.add_root(node)?,
                // Emit the cursor edge once the saved slot and dimensions agree.
                LocalFact::Strong(LocalNode::ForInEnumeration(_), _) => {}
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
                | LocalFact::SpreadHeader { .. }
                | LocalFact::SpreadValue { .. }
                | LocalFact::EnumerationOwner { .. }
                | LocalFact::EnumerationName { .. }
                | LocalFact::BufferPage { .. }
                | LocalFact::SymbolMetadata { .. }
                | LocalFact::SymbolText { .. } => {}
            }
        }
        Ok(())
    }

    // The final endpoint sweep also sees internal activation edges. Check
    // guest roles at the join, before that distinction is lost.
    fn require_guest_value(&self, node: LocalNode) -> Result<(), StoreError> {
        match node {
            Object(id) => self.authority.require_guest_object(id),
            LocalNode::DynamicSymbol(_)
            | LocalNode::WellKnownSymbol(_)
            | LocalNode::Intrinsic(_)
            | LocalNode::ByteOut { .. } => Ok(()),
            _ => Err(corrupt("private identity in guest value")),
        }
    }

    fn weak_endpoint(&mut self, node: LocalNode) -> Result<(), StoreError> {
        match node {
            Object(id) => self.authority.require_guest_object(id)?,
            LocalNode::DynamicSymbol(id) => self.scalars.require_weak_symbol(id)?,
            LocalNode::ByteOut {
                authority,
                operation,
            } => {
                self.authority.require_endowment(authority, operation)?;
            }
            LocalNode::Intrinsic(_) | LocalNode::WellKnownSymbol(_) => {}
            _ => return Err(corrupt("private identity in weak endpoint")),
        }
        self.node(node)
    }

    fn registration_edges(
        &mut self,
        owner: crate::heap::ObjectId,
        cell: core::num::NonZeroU64,
        token: Option<LocalNode>,
        held: Option<LocalNode>,
    ) -> Result<(), StoreError> {
        if let Some(token) = token {
            self.weak_endpoint(token)?;
            self.graph
                .add_weak_locator(token, WeakLocator::Token(owner, cell))?;
        }
        if let Some(held) = held {
            self.require_guest_value(held)?;
            self.edge(Object(owner), held)?;
        }
        Ok(())
    }

    fn join(&mut self, joined: Joined) -> Result<(), StoreError> {
        // Count the source obligations independently from the index writes.
        let expected = match joined {
            Joined::Cell { token, .. } => 1 + u64::from(token.is_some()),
            Joined::Cleared { token, .. } => u64::from(token.is_some()),
            Joined::WeakMap { .. } | Joined::WeakSet { .. } => 1,
            _ => 0,
        };
        self.locator_count = self
            .locator_count
            .checked_add(expected)
            .ok_or_else(|| corrupt("weak index extent overflow"))?;
        match joined {
            Joined::Registry {
                owner,
                realm,
                callback,
            } => {
                self.authority.require_registry_callback(realm, callback)?;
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
                self.weak_endpoint(target)?;
                self.graph
                    .add_weak_locator(target, WeakLocator::Target(owner, cell))?;
                self.registration_edges(owner, cell, token, held)?;
                #[cfg(all(test, feature = "native-sqlite"))]
                self.cells.insert(cell, (Object(owner), target));
            }
            Joined::Cleared {
                owner,
                cell,
                token,
                held,
                ..
            } => {
                self.registration_edges(owner, cell, token, held)?;
            }
            Joined::WeakMap { owner, key, value } => {
                self.weak_endpoint(key)?;
                self.graph.add_weak_locator(key, WeakLocator::Map(owner))?;
                if let Some(value) = value {
                    self.require_guest_value(value)?;
                    self.node(value)?;
                    self.graph.add_ephemeron(Object(owner), key, value)?;
                }
            }
            Joined::WeakSet { owner, key } => {
                self.weak_endpoint(key)?;
                self.graph.add_weak_locator(key, WeakLocator::Set(owner))?;
            }
            Joined::Owner { owner, .. } => self.node(Object(owner))?,
            Joined::CellAllocationFloor(_) => {}
        }
        Ok(())
    }
}

// A phase cursor is exclusive to the owning verification. Later phases
// consume obligations staged by earlier ones. Any error invalidates the image.
#[derive(Clone, Debug, Eq, PartialEq)]
enum Phase {
    Authority(Option<authority::Key>),
    Weak(Option<crate::heap::finalization_reachability::relationships::Key>),
    History(Option<Order>),
    Collections(Option<collections::Key>),
    Scheduler(Option<promise_relationships::Key>),
    Bridge(Option<bridge::Key>),
    Aggregate(Option<aggregate::Key>),
    Drains(Option<drain::Key>),
    Finally(Option<crate::heap::ObjectId>),
    Frames(Option<async_relationships::Key>),
    Generators(Option<generators::Key>),
    Parked(Option<parked::Key>),
    Classes(Option<classes::Key>),
    ClassPlan(classes::Key, classes::PlanCursor),
    Closures(Option<closures::Key>),
    Captures(closures::Capture),
    Iterators(Option<iterators::Key>),
    Binary(Option<binary::Key>),
    Proxies(Option<proxies::Key>),
    Templates(Option<templates::Key>),
    Spreads(Option<u64>),
    Enumerations(Option<enumerations::Key>),
    Properties(Option<properties::Key>),
    Prototypes([Option<crate::heap::ObjectId>; 3]),
    Scalars(Option<scalars::Key>),
    Endpoints(Option<LocalNode>),
    Complete,
}

struct Verification<'a> {
    directory: InventoryDirectory<'a>,
    // A private successor view needs an independent record of prior edits.
    // Public format-68 inventories never enter the successor decoder.
    history: Option<&'a dyn HistoryView>,
    grant: Reads,
    current_code: Option<VerifiedCode>,
    image: ProjectionImage,
    phase: Phase,
}

impl Verification<'_> {
    fn advance(&mut self) -> Result<(), StoreError> {
        // One canonical family successor (including its miss), or one
        // continuation check for a plan, capture or prototype obligation.
        self.grant.fuel.unit()?;
        self.phase = match self.phase.clone() {
            Phase::Authority(after) => match self.image.authority.next_key(after) {
                Some(index) => {
                    self.grant.fuel.unit()?;
                    self.check_authority(index)?;
                    Phase::Authority(Some(index))
                }
                None => Phase::Weak(None),
            },
            Phase::Weak(after) => match self.image.weak.next_key(after) {
                Some(key) => {
                    self.grant.fuel.unit()?;
                    self.check_weak(key)?;
                    Phase::Weak(Some(key))
                }
                None if self.history.is_some() || self.grant.fuel.enabled() => Phase::History(None),
                None => Phase::Collections(None),
            },
            Phase::History(after) => {
                // A first-GC estimate pays the same two probes as a bound
                // writer with no history. Keep the historical decoder strict.
                let empty = crate::store::finalization_eligibility::history::History::default();
                let history = self.history.unwrap_or(&empty);
                let observed = self.image.weak.next_eligible(after);
                self.grant.fuel.unit()?;
                if history.last_collection()? != self.image.weak.collection() {
                    return Err(corrupt("eligibility collection position changed"));
                }
                self.grant.fuel.unit()?;
                if history.next_pending(after)? != observed {
                    return Err(corrupt(
                        "eligibility inventory disagrees with collection history",
                    ));
                }
                match observed {
                    Some(cell) if after.is_none_or(|prior| prior < cell.order) => {
                        Phase::History(Some(cell.order))
                    }
                    Some(_) => return Err(corrupt("eligibility order did not advance")),
                    None => Phase::Collections(None),
                }
            }
            Phase::Collections(after) => match self.image.collections.next_key(after) {
                Some(index) => {
                    self.grant.fuel.unit()?;
                    self.image.check_collections(index)?;
                    Phase::Collections(Some(index))
                }
                None => Phase::Scheduler(None),
            },
            Phase::Scheduler(after) => match self.image.scheduler.next_key(after) {
                Some(index) => {
                    self.grant.fuel.unit()?;
                    self.check_scheduler(index)?;
                    Phase::Scheduler(Some(index))
                }
                None => Phase::Bridge(None),
            },
            Phase::Bridge(after) => match self.image.bridge.next_key(after) {
                Some(index) => {
                    self.grant.fuel.unit()?;
                    self.check_bridge(index)?;
                    Phase::Bridge(Some(index))
                }
                None => Phase::Aggregate(None),
            },
            Phase::Aggregate(after) => match self.image.aggregate.next_key(after) {
                Some(index) => {
                    self.grant.fuel.unit()?;
                    self.check_aggregate(index)?;
                    Phase::Aggregate(Some(index))
                }
                None => Phase::Drains(None),
            },
            Phase::Drains(after) => match self.image.drains.next_key(after) {
                Some(index) => {
                    self.grant.fuel.unit()?;
                    self.check_drains(index)?;
                    Phase::Drains(Some(index))
                }
                None => Phase::Finally(None),
            },
            Phase::Finally(after) => match self.image.finally.next_key(after) {
                Some(owner) => {
                    self.grant.fuel.unit()?;
                    self.check_finally(owner)?;
                    Phase::Finally(Some(owner))
                }
                None => Phase::Frames(None),
            },
            Phase::Frames(after) => match self.image.frames.next_key(after) {
                Some(index) => {
                    self.grant.fuel.unit()?;
                    self.check_frames(index)?;
                    Phase::Frames(Some(index))
                }
                None => Phase::Generators(None),
            },
            Phase::Generators(after) => match self.image.generators.next_key(after) {
                Some(index) => {
                    self.grant.fuel.unit()?;
                    let program =
                        if let Some(layout) = self.image.generators.required_code(index)? {
                            let grant = self
                                .image
                                .authority
                                .require_grant(layout.home.0, layout.artifact)?;
                            let program =
                                read_code(&self.directory, &self.grant, layout.artifact)?.program;
                            if program.source_digest() != Some(grant.source)
                                || self.image.authority.require_compartment(layout.home.0)?
                                    != layout.global
                            {
                                return Err(corrupt(
                                    "wrong generator suspension Code source or global",
                                ));
                            }
                            Some(program)
                        } else {
                            None
                        };
                    self.image
                        .generators
                        .verify(index, program.as_ref(), &self.image.sites)?;
                    if let (generators::Key::Frame(owner), Some(_)) = (index, &program) {
                        self.image.parked.require_count(
                            parked::Activation::generator(owner)?,
                            self.image.generators.class_count(owner)?,
                        )?;
                    }
                    self.image
                        .generators
                        .join_spread(index, &mut self.image.spreads)?;
                    Phase::Generators(Some(index))
                }
                None => Phase::Parked(None),
            },
            Phase::Parked(after) => match self.image.parked.next_key(after) {
                Some(key) => {
                    self.grant.fuel.unit()?;
                    self.check_parked(key)?;
                    Phase::Parked(Some(key))
                }
                None => Phase::Classes(None),
            },
            Phase::Classes(after) => match self.image.classes.next_key(after) {
                Some(index) => {
                    self.grant.fuel.unit()?;
                    let artifact = self.image.classes.required_code(index)?;
                    let code = cached_code(
                        &mut self.current_code,
                        &self.directory,
                        &self.grant,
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
                    &self.directory,
                    &self.grant,
                    plan.artifact,
                )?;
                match self.image.classes.verify_plan_step(plan, code)? {
                    Some(next) => Phase::ClassPlan(index, next),
                    None => Phase::Classes(Some(index)),
                }
            }
            Phase::Closures(after) => match self.image.closures.next_key(after.as_ref()) {
                Some(index) => {
                    self.grant.fuel.unit()?;
                    let joined = self.image.closures.verify(&index, &self.image.authority)?;
                    let mut next = Phase::Closures(Some(index));
                    if let Some(site) = joined.site {
                        let program = cached_code(
                            &mut self.current_code,
                            &self.directory,
                            &self.grant,
                            site.artifact,
                        )?;
                        let pending = self.image.closures.verify_site(site, program)?;
                        self.image
                            .classes
                            .verify_closure_obligations(site, pending, program)?;
                        if let Some(capture) = self.image.closures.captured_scopes(site, program)? {
                            next = Phase::Captures(capture);
                        }
                    }
                    for (from, to) in joined.edges() {
                        self.image.edge(from, to)?;
                    }
                    next
                }
                None => Phase::Iterators(None),
            },
            Phase::Captures(cursor) => {
                // This phase immediately follows this closure's Code check.
                // No other entry may replace the single-program cache meanwhile.
                let program = self
                    .current_code
                    .as_ref()
                    .map(|code| &code.program)
                    .filter(|program| program.identity() == Some(cursor.site.artifact))
                    .ok_or_else(|| corrupt("lost verified closure Code"))?;
                match self.image.closures.check_capture(cursor, program)? {
                    Some(next) => Phase::Captures(next),
                    None => Phase::Closures(Some(closures::Key::Callable(cursor.site.owner))),
                }
            }
            Phase::Iterators(after) => match self.image.iterators.next_key(after) {
                Some(index) => {
                    self.grant.fuel.unit()?;
                    match self.image.iterators.verify(index, &self.image.authority)? {
                        iterators::Joined::NoEdges
                        | iterators::Joined::ArrayIterator { receiver: None, .. } => {}
                        iterators::Joined::ArrayIterator {
                            owner,
                            receiver: Some(receiver),
                        } => self.image.edge(Object(owner), receiver)?,
                        iterators::Joined::NeedsRegExpValidation { owner } => {
                            self.image.iterators.verify_regexp(owner, |key, max| {
                                reread(&self.directory, &self.grant, key, max)
                            })?;
                        }
                    }
                    Phase::Iterators(Some(index))
                }
                None => Phase::Binary(None),
            },
            Phase::Binary(after) => match self.image.binary.next_key(after) {
                Some(index) => {
                    self.grant.fuel.unit()?;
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
                    self.grant.fuel.unit()?;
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
                    self.grant.fuel.unit()?;
                    let artifact = index.artifact();
                    let code = cached_code(
                        &mut self.current_code,
                        &self.directory,
                        &self.grant,
                        artifact,
                    )?;
                    let joined = self.image.templates.verify(index, code, |key, max| {
                        reread(&self.directory, &self.grant, key, max)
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
                    Phase::Spreads(None)
                }
            },
            Phase::Spreads(after) => match self.image.spreads.next_key(after) {
                Some(id) => {
                    self.grant.fuel.unit()?;
                    self.image.spreads.verify(id)?;
                    Phase::Spreads(Some(id))
                }
                None => Phase::Enumerations(None),
            },
            Phase::Enumerations(after) => match self.image.enumerations.next_key(after) {
                Some(index) => {
                    self.grant.fuel.unit()?;
                    if let enumerations::Joined::Cursor { id, object } =
                        self.image.enumerations.verify(index)?
                    {
                        if let Some(target) = Identity::from_value(object)? {
                            self.image
                                .edge(LocalNode::ForInEnumeration(id), target.into())?;
                        }
                    }
                    Phase::Enumerations(Some(index))
                }
                None => Phase::Properties(None),
            },
            Phase::Properties(after) => match self.image.properties.next_key(after.as_ref()) {
                Some(index) => {
                    self.grant.fuel.unit()?;
                    let joined = self
                        .image
                        .properties
                        .verify(&index, &self.image.authority)?;
                    for (from, to) in joined.edges() {
                        self.image.edge(from, to)?;
                    }
                    Phase::Properties(Some(index))
                }
                None => Phase::Prototypes(self.image.prototypes.position()),
            },
            Phase::Prototypes(_) => {
                if self
                    .image
                    .properties
                    .prototype_step(&mut self.image.prototypes)?
                {
                    Phase::Scalars(None)
                } else {
                    Phase::Prototypes(self.image.prototypes.position())
                }
            }
            Phase::Scalars(after) => match self.image.scalars.next_key(after) {
                Some(index) => {
                    self.grant.fuel.unit()?;
                    match self.image.scalars.verify(index)? {
                        scalars::Joined::NoEdges => {}
                        scalars::Joined::SymbolWrapper { owner, symbol } => {
                            self.image.edge(Object(owner), symbol)?
                        }
                        scalars::Joined::RegisteredSymbol {
                            id,
                            text_key,
                            text_bytes,
                        } => {
                            let width = usize::try_from(text_bytes)
                                .map_err(|_| corrupt("invalid Symbol text width"))?;
                            let text = reread(&self.directory, &self.grant, &text_key, width)?
                                .ok_or_else(|| corrupt("missing registered Symbol text"))?;
                            let probe = self.image.scalars.registry_probe(id, &text)?;
                            let body = reread(&self.directory, &self.grant, probe.key(), 8)?
                                .ok_or_else(|| corrupt("missing Symbol registry mapping"))?;
                            let root = self.image.scalars.verify_registry(probe, &body)?;
                            self.image.graph.add_root(root)?;
                        }
                    }
                    Phase::Scalars(Some(index))
                }
                None => Phase::Endpoints(None),
            },
            Phase::Endpoints(after) => match self.image.graph.next_node(after) {
                Some(node) => {
                    self.grant.fuel.unit()?;
                    match node {
                        Object(id) => self.image.authority.require_object(id)?,
                        LocalNode::DynamicSymbol(id) => self.image.scalars.require_symbol(id)?,
                        LocalNode::Compartment(home) => {
                            self.image.authority.require_compartment(home)?;
                        }
                        LocalNode::ByteOut {
                            authority,
                            operation,
                        } => {
                            self.image
                                .authority
                                .require_endowment(authority, operation)?;
                        }
                        _ => {}
                    }
                    self.image.max_name_width =
                        self.image.max_name_width.max(marker::node_width(node));
                    Phase::Endpoints(Some(node))
                }
                None => Phase::Complete,
            },
            Phase::Complete => Phase::Complete,
        };
        Ok(())
    }

    fn check_authority(&mut self, index: authority::Key) -> Result<(), StoreError> {
        let image = &mut self.image;
        image.authority.verify(index)?;
        Ok(())
    }

    fn check_weak(
        &mut self,
        key: crate::heap::finalization_reachability::relationships::Key,
    ) -> Result<(), StoreError> {
        let image = &mut self.image;
        image.join(image.weak.verify(key)?)?;
        Ok(())
    }

    fn check_scheduler(&mut self, index: promise_relationships::Key) -> Result<(), StoreError> {
        let image = &mut self.image;
        // The test observes these edges on known guest records. The cross-
        // family obligations remain open until their owning adapters join.
        match image.scheduler.verify(index)? {
            promise_relationships::Joined::Complete => {}
            promise_relationships::Joined::NeedsScriptGrant { home, artifact } => {
                image.authority.require_grant(home, artifact)?;
            }
            promise_relationships::Joined::NeedsContinuation {
                promise,
                index,
                home,
                continuation,
            } => {
                image
                    .frames
                    .accept_resume(promise, index, home, continuation)?;
            }
            promise_relationships::Joined::NeedsInternalHandlers {
                promise,
                index,
                fulfilled,
                rejected,
            } => {
                image
                    .bridge
                    .accept_internal_handlers(promise, index, fulfilled, rejected)?;
            }
        }
        Ok(())
    }

    fn check_bridge(&mut self, index: bridge::Key) -> Result<(), StoreError> {
        let image = &mut self.image;
        match image.bridge.verify(index, &image.scheduler)? {
            bridge::Joined::NoEdges => {}
            bridge::Joined::NeedsAsyncSlot {
                continuation,
                index,
                iterator,
                next,
                ..
            } => {
                image.frames.verify(async_relationships::Key::Slot(
                    continuation,
                    async_relationships::SlotFamily::ForOf,
                    index,
                ))?;
                let from = LocalNode::Continuation(continuation);
                image.edge(from, iterator.into())?;
                if let Some(next) = next {
                    image.edge(from, next.into())?;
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
                image.edge(from, LocalNode::Compartment(home))?;
                image.edge(from, LocalNode::PromiseCapability(result))?;
                if let Some(iterator) = close_iterator {
                    image.edge(from, iterator.into())?;
                }
            }
            bridge::Joined::NeedsAsyncGeneratorDrain {
                promise,
                index,
                fulfilled,
                rejected,
            } => {
                image
                    .drains
                    .accept_drain(promise, index, fulfilled, rejected)?;
            }
        }
        Ok(())
    }

    fn check_aggregate(&mut self, index: aggregate::Key) -> Result<(), StoreError> {
        let image = &mut self.image;
        if let aggregate::Key::Aggregate(id) = index {
            image.claim_scheduler_id(id)?;
        }
        let joined = image
            .aggregate
            .verify(index, &image.authority, &image.scheduler)?;
        for (from, to) in joined.edges() {
            image.edge(from, to)?;
        }
        Ok(())
    }

    fn check_drains(&mut self, index: drain::Key) -> Result<(), StoreError> {
        let image = &mut self.image;
        match image.drains.verify(index, &image.scheduler)? {
            drain::Joined::NoEdges => {}
            drain::Joined::Generator { generator, home } => {
                image.authority.require_compartment(home)?;
                image.edge(Object(generator), LocalNode::Compartment(home))?;
            }
            drain::Joined::Drain {
                token,
                generator,
                home,
                fulfilled,
                rejected,
                ..
            } => {
                image.authority.require_compartment(home)?;
                image.claim_scheduler_id(token)?;
                let owner = LocalNode::AsyncGeneratorDrain(token);
                image.edge(Object(generator), owner)?;
                image.edge(owner, Object(generator))?;
                image.edge(owner, LocalNode::Compartment(home))?;
                for handler in [fulfilled, rejected] {
                    image.edge(LocalNode::InternalHandler(handler), owner)?;
                }
            }
            drain::Joined::Request {
                generator,
                capability,
                value,
                ordinal,
                kind,
            } => {
                image.generators.accept_request(generator, ordinal, kind)?;
                image.edge(Object(generator), LocalNode::PromiseCapability(capability))?;
                if let Some(value) = value {
                    image.edge(Object(generator), value.into())?;
                }
            }
            drain::Joined::NeedsActivation {
                generator,
                activation,
            } => {
                image.claim_scheduler_id(activation)?;
                image.generators.accept_activation(generator, activation)?;
                image.edge(Object(generator), LocalNode::Continuation(activation))?;
            }
        }
        Ok(())
    }

    fn check_finally(&mut self, owner: crate::heap::ObjectId) -> Result<(), StoreError> {
        let image = &mut self.image;
        let capture = image.finally.verify(owner, &image.authority, |id, usage| {
            image
                .scheduler
                .require_capture_value(id, matches!(usage, finally::CaptureUse::Callable))
        })?;
        for (from, to) in finally_edges(capture) {
            image.edge(from, to)?;
        }
        Ok(())
    }

    fn check_parked(&mut self, key: parked::Key) -> Result<(), StoreError> {
        use parked::Activation::*;
        let image = &mut self.image;
        let (owner, slot) = key;
        let expected = match owner {
            Async(id) => {
                let context = image
                    .slot_contexts
                    .get(&id)
                    .ok_or_else(|| corrupt("missing async class slot owner"))?;
                image.frames.expected_class(id, context, slot)?
            }
            Generator(id) => image.generators.expected_class(Object(id), slot)?,
            AsyncGenerator(id) => image
                .generators
                .expected_class(LocalNode::Continuation(id), slot)?,
        }
        .ok_or_else(|| corrupt("class slot outside verified activation"))?;
        let (from, to) =
            image
                .parked
                .verify(key, expected, &mut image.classes, &image.authority)?;
        image.edge(from, to)
    }

    fn check_frames(&mut self, index: async_relationships::Key) -> Result<(), StoreError> {
        let image = &mut self.image;
        if let async_relationships::Key::Slot(id, family, slot) = index {
            let candidate = image
                .frames
                .candidate(id, family, slot)
                .ok_or_else(|| corrupt("missing ordinary async candidate"))?;
            let context = image
                .slot_contexts
                .get(&id)
                .ok_or_else(|| corrupt("unverified ordinary async slot owner"))?;
            context.verify(slot, candidate)?;
            if let verified_slots::Candidate::Spread { offset, builder } = candidate {
                image.spreads.accept(
                    spreads::Activation::Async(id),
                    slot,
                    builder,
                    offset,
                    context.spread_kind(slot)?,
                )?;
            }
        }
        match image.frames.verify(index)? {
            async_relationships::Joined::NoEdges => {}
            async_relationships::Joined::NeedsSite {
                header,
                continuation,
            } => {
                image.claim_scheduler_id(continuation)?;
                let home = header.home.0;
                image.scheduler.require_open_result(header.result.0, home)?;
                if image.authority.require_compartment(home)? != header.global {
                    return Err(corrupt("wrong suspended function global"));
                }
                let code = image.authority.require_grant(home, header.artifact)?;
                let program = read_code(&self.directory, &self.grant, header.artifact)?.program;
                if program.source_digest() != Some(code.source) {
                    return Err(corrupt("wrong suspension Code source"));
                }
                let verified = image.sites.verify(continuation, header, &program)?;
                let context = image.frames.context(
                    continuation,
                    &verified.site,
                    &program,
                    verified.captured_scopes,
                )?;
                image.parked.require_count(
                    parked::Activation::Async(continuation),
                    context.class_count(),
                )?;
                if image.slot_contexts.insert(continuation, context).is_some() {
                    return Err(corrupt("duplicate ordinary async slot context"));
                }
            }
            async_relationships::Joined::NeedsAsyncGeneratorOwner {
                promise,
                index,
                home,
                continuation,
            } => {
                image
                    .generators
                    .accept_resume(continuation, promise, index, home)?;
            }
        }
        Ok(())
    }
}

#[cfg(all(test, feature = "native-sqlite"))]
pub(crate) use projection::projected_edits;
#[cfg(all(test, feature = "native-sqlite"))]
pub(crate) use projection::witnesses;
#[cfg(all(test, feature = "native-sqlite"))]
pub(crate) use projection::{measure, subsequent_edits};

#[test]
fn derived_scopes_cannot_supply_weak_map_values_or_registry_holdings() {
    use crate::heap::{derived::DERIVED_SCOPE_TAG, object_key, ObjectId, OBJECT_ALLOCATION_KEY};
    use core::num::NonZeroU64;

    let owner = ObjectId::from_bytes(1u64.to_be_bytes());
    let scope = ObjectId::from_bytes(2u64.to_be_bytes());
    let payload = Some(Object(scope));
    let target = LocalNode::Intrinsic("Map");
    let cell = NonZeroU64::MIN;
    for role in [
        Joined::WeakMap {
            owner,
            key: target,
            value: payload,
        },
        Joined::Cell {
            owner,
            cell,
            target,
            token: None,
            held: payload,
        },
        Joined::Cleared {
            owner,
            cell,
            collection: cell,
            token: None,
            held: payload,
        },
    ] {
        let mut image = ProjectionImage::new(GraphBuilder::default(), RegistrationProfile::Cleanup);
        image
            .observe(
                &PointKey {
                    space: Space::Allocation,
                    key: OBJECT_ALLOCATION_KEY.to_vec(),
                },
                &scope.to_bytes(),
            )
            .unwrap();
        image
            .observe(&object_key(scope, 1), &[DERIVED_SCOPE_TAG])
            .unwrap();
        image.authority.require_object(scope).unwrap();
        image.node(Object(owner)).unwrap();
        let error = image.join(role).unwrap_err();
        assert_eq!(error.kind, StoreErrorKind::Corrupt);
        assert!(
            error.diagnostic.contains("derived scope"),
            "{role:?}: {error:?}"
        );
    }
}

#[test]
fn an_unknown_address_never_becomes_an_empty_edge_list() {
    let key = PointKey {
        space: crate::store::Space::Execution,
        key: b"unknown-saved-value/".to_vec(),
    };
    let mut image = ProjectionImage::new(GraphBuilder::default(), RegistrationProfile::Active);
    assert_eq!(
        image.observe(&key, &[0]).unwrap_err().kind,
        StoreErrorKind::UnsupportedFormat
    );
}

#[test]
fn an_issued_scheduler_id_cannot_be_reused_for_another_record_family() {
    let mut image = ProjectionImage::new(GraphBuilder::default(), RegistrationProfile::Active);
    let key = crate::heap::promise::allocation_key();
    image.observe(&key, &2u64.to_be_bytes()).unwrap();
    image.claim_scheduler_id(1).unwrap();
    assert_eq!(
        image.claim_scheduler_id(1).unwrap_err().kind,
        StoreErrorKind::Corrupt
    );
    assert_eq!(
        image.claim_scheduler_id(3).unwrap_err().kind,
        StoreErrorKind::Corrupt
    );
    image.claim_scheduler_id(2).unwrap();
}

#[test]
fn active_strong_collection_memberships_require_guest_object_endpoints() {
    use crate::{
        heap::{derived::DERIVED_SCOPE_TAG, object_key, Heap, ObjectKind, Value},
        store::{
            finalization_inventory::{
                advancing_budget, FinalizationInventorySource, InventoryResult,
            },
            MemoryStore, Store, StoreGroup,
        },
    };

    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    group.enable_finalization_cells_format().unwrap();
    group.begin_delivery().unwrap();
    let mut heap = Heap::new(&mut group);
    let key = heap.allocate(ObjectKind::Ordinary).unwrap();
    let value = heap.allocate(ObjectKind::Ordinary).unwrap();
    let member = heap.allocate(ObjectKind::Ordinary).unwrap();
    let map = heap.allocate(ObjectKind::Map).unwrap();
    let set = heap.allocate(ObjectKind::Set).unwrap();
    heap.map_set(map, &Value::Object(key), &Value::Object(value))
        .unwrap();
    heap.set_add(set, &Value::Object(member)).unwrap();
    group.finish_delivery().unwrap();

    let source = group.finalization_inventory().unwrap();
    let budget = advancing_budget(64, 64).unwrap();
    for substituted in [None, Some(key), Some(value), Some(member)] {
        let header = substituted.map(|id| object_key(id, 1));
        let mut image = ProjectionImage::new(GraphBuilder::default(), RegistrationProfile::Active);
        let mut after = None;
        loop {
            match source.next_point(after.as_ref(), budget).outcome.unwrap() {
                InventoryResult::Point { cursor, value } => {
                    let record = if header.as_ref() == Some(cursor.key()) {
                        &[DERIVED_SCOPE_TAG]
                    } else {
                        value.as_slice()
                    };
                    image.observe(cursor.key(), record).unwrap();
                    after = Some(cursor);
                }
                InventoryResult::Exhausted => break,
                InventoryResult::Deferred => panic!("small collection record deferred"),
            }
        }
        let mut after = None;
        let result = loop {
            let Some(key) = image.collections.next_key(after) else {
                break Ok(());
            };
            if let Err(error) = image.check_collections(key) {
                break Err(error);
            }
            after = Some(key);
        };
        if substituted.is_some() {
            assert_eq!(result.unwrap_err().kind, StoreErrorKind::Corrupt);
        } else {
            result.unwrap();
        }
    }
}
