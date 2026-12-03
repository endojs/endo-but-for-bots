//! Positive traversal of an already collected, coherent native point inventory.

use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
};

use pigiron_promise_jobs::{
    CapabilityId, CompartmentId, Completion, ContinuationId, PromiseId, PromiseState, ValueId,
};

use super::{
    allocation,
    async_code::{self, CodeCache, FrameView, SiteCache},
    async_slots,
    bytes::PAGE_BYTES,
    capabilities, classify_point_impl, corrupt, finally, iterators, map, promises, FrameRecord,
    InventoryPoint, ObjectId, ObjectKind, PointDetails, PointEdge, PointKey, PointOwner, PointRole,
    StoreError,
};
use crate::{
    heap::promise_finally::{FinallyCapture, OBJECT_TAG as FINALLY_TAG},
    program_wire::validate_closure_grant,
    store::{incompatible_format, Space, OBJECT_METHODS_FORMAT},
};

/// Diagnostic results in input order. A point outside either list had a
/// classified role but no positive path in the interpreted graph.
#[derive(Debug, Eq, PartialEq)]
pub struct Reachability<'a> {
    pub reached: Vec<&'a PointKey>,
    /// Unknown roles, unfinished execution diagnostics, invalid companion
    /// relations, and reached records with an unresolved reference.
    /// This list may overlap reached.
    pub unresolved: Vec<&'a PointKey>,
}

/// Walk one complete point inventory supplied by the caller. The input must
/// come from the same stable head and satisfy the normal checkpoint contract.
/// The result covers positive paths in the interpreted graph. It is neither
/// checkpoint validation nor a proof that an unreached point is dead.
///
/// This operation performs no store I/O and has no maintenance allowance.
/// The expected traversal cost is linear in points plus their emitted edges,
/// after local decoding and verification of artifact bodies.
pub fn classify_reachability<'a>(
    format: &str,
    points: impl IntoIterator<Item = (&'a PointKey, &'a [u8])>,
) -> Result<Reachability<'a>, StoreError> {
    if format != OBJECT_METHODS_FORMAT {
        return Err(incompatible_format());
    }
    let mut view = FrameView::default();
    let mut code_cache = CodeCache::new();
    let mut closures = HashMap::new();
    let mut graph = Graph::default();
    let mut globals = HashMap::new();
    let mut guests = HashMap::new();
    let mut brands = HashMap::new();
    let mut frame_headers = HashMap::new();
    let mut active_frame_keys = HashSet::new();
    let mut frame_slots = HashMap::<u64, Vec<usize>>::new();
    let mut buffers = HashMap::new();
    let mut finally_headers = HashMap::new();
    let mut roles = Vec::new();
    let mut roots = Vec::new();
    for (key, bytes) in points {
        if !view.insert(key, bytes) {
            return Err(corrupt("duplicate inventory point"));
        }
        let mut details = PointDetails::default();
        let role = classify_point_impl(format, key, bytes, Some(&mut details))?;
        let index = roles.len();
        let owner = match &role {
            PointRole::NamedRoot(_)
            | PointRole::ObjectAllocationFloor(_)
            | PointRole::PromiseAllocationFloor(_)
            | PointRole::CompartmentAllocationFrontier(_)
            | PointRole::ForInAllocationFloor(_)
            | PointRole::SpreadAllocationFloor(_)
            | PointRole::PromiseQueue { .. }
            | PointRole::Admission { .. } => {
                roots.push(index);
                None
            }
            PointRole::ActiveAsyncRoot(edge) => {
                let PointEdge::AsyncFrame(frame) = edge else {
                    unreachable!("active async root names a frame");
                };
                active_frame_keys.insert(frame.key.clone());
                roots.push(index);
                None
            }
            PointRole::GlobalRegistration {
                compartment,
                global,
            } => {
                globals.insert(*compartment, *global);
                roots.push(index);
                None
            }
            PointRole::GuestRegistration {
                compartment,
                receiver,
            } => {
                guests.insert(*compartment, *receiver);
                roots.push(index);
                None
            }
            PointRole::OrdinaryObject(owner) => {
                graph.objects.insert(*owner, ObjectKind::Ordinary);
                Some(PointOwner::Object(*owner))
            }
            PointRole::PlainFunction(owner) => {
                graph.objects.insert(*owner, ObjectKind::Function);
                graph.plain_functions.insert(*owner);
                Some(PointOwner::Object(*owner))
            }
            PointRole::ObjectHeader { owner, kind, .. } => {
                graph.objects.insert(*owner, *kind);
                if bytes == [FINALLY_TAG] {
                    finally_headers.insert(*owner, index);
                }
                if let Some(length) = details.buffer_length {
                    buffers.insert(*owner, length);
                }
                Some(PointOwner::Object(*owner))
            }
            PointRole::ObjectCompanion { .. }
                if details
                    .map
                    .as_ref()
                    .is_some_and(map::MapRecord::is_companion)
                    || details
                        .iterator
                        .as_ref()
                        .is_some_and(iterators::IteratorRecord::is_companion) =>
            {
                None
            }
            PointRole::StringProperty { owner, .. }
            | PointRole::ObjectCompanion { owner, .. }
            | PointRole::MethodHome {
                callable: owner, ..
            } => Some(PointOwner::Object(*owner)),
            PointRole::Closure { callable, .. } => {
                closures.insert(*callable, index);
                Some(PointOwner::Object(*callable))
            }
            PointRole::GuestBrand {
                receiver,
                compartment,
                global,
            } => {
                brands.insert(*receiver, (*compartment, *global));
                Some(PointOwner::Object(*receiver))
            }
            PointRole::OwnedBinding { owner, .. } => Some(*owner),
            PointRole::EndowmentHome { identity, tag, .. } => {
                graph.endowments.insert((*identity, *tag), index);
                None
            }
            PointRole::Artifact { identity, .. } => {
                let program = details.artifact.take().expect("verified artifact program");
                code_cache.insert(*identity, Rc::new(program));
                graph.artifacts.insert(*identity, index);
                None
            }
            PointRole::ForInCursor { .. }
            | PointRole::ForInName { .. }
            | PointRole::AsyncFrameHeader(_)
            | PointRole::PromiseState { .. }
            | PointRole::PromiseValue { .. }
            | PointRole::PromiseScriptAssociation { .. }
            | PointRole::PromiseFinallyCapture { .. }
            | PointRole::PendingReaction { .. }
            | PointRole::PromiseCapability { .. }
            | PointRole::ResolverSlots { .. }
            | PointRole::ResolverGate(_)
            | PointRole::BinaryPage { .. }
            | PointRole::Unclassified => None,
        };
        match &details.frame {
            Some(FrameRecord::Header { frame, .. }) => {
                graph.frames.insert(address(key), index);
                frame_headers.insert(frame.0, index);
            }
            Some(FrameRecord::Slot(slot)) => {
                frame_slots.entry(slot.frame.0).or_default().push(index);
            }
            None => {}
        }
        if let Some(owner) = owner {
            graph.owned.entry(owner).or_default().push(index);
        }
        roles.push((key, role, details));
    }
    graph.compartments = globals
        .iter()
        .filter_map(|(id, global)| {
            let marker = PointKey {
                space: Space::Root,
                key: [b"script-global-identity/".as_slice(), &global.to_bytes()].concat(),
            };
            (view.get(&marker).is_some()
                && graph.objects.get(global) == Some(&ObjectKind::Ordinary))
            .then_some(*id)
        })
        .collect();
    let mut seen = vec![false; roles.len()];
    let mut unresolved = vec![false; roles.len()];
    let registration_agrees = |id, receiver| {
        globals
            .get(&id)
            .filter(|global| {
                guests.get(&id) == Some(&receiver) && brands.get(&receiver) == Some(&(id, **global))
            })
            .copied()
    };
    for (index, (_, role, details)) in roles.iter().enumerate() {
        unresolved[index] = match role {
            PointRole::BinaryPage { owner, number } => {
                // Check every present page after collecting the buffer headers,
                // including pages whose owner will never be reached.
                let start = u64::from(*number) * u64::from(PAGE_BYTES);
                if buffers
                    .get(owner)
                    .is_some_and(|&length| start < u64::from(length))
                {
                    graph
                        .owned
                        .entry(PointOwner::Object(*owner))
                        .or_default()
                        .push(index);
                    false
                } else {
                    true
                }
            }
            PointRole::Unclassified => true,
            PointRole::PromiseScriptAssociation { artifact, home, .. } => {
                !graph.compartments.contains(&home.0)
                    || guests.get(&home.0).is_some_and(|receiver| {
                        registration_agrees(home.0, *receiver).is_none()
                            || graph.objects.get(receiver) != Some(&ObjectKind::Ordinary)
                    })
                    || code_cache.get(artifact).is_none_or(|program| {
                        validate_closure_grant(&mut view, home.0, program).is_err()
                    })
            }
            _ => details.view.is_some_and(|view| {
                !buffers
                    .get(&view.buffer)
                    .is_some_and(|&length| view.fits_buffer(length))
            }),
        };
    }
    let map_points = map::select(&roles, &mut unresolved, |edge| graph.value_exists(edge));
    let iterator_points =
        iterators::select(&roles, &mut unresolved, |edge| graph.value_exists(edge));
    for (owner, index) in map_points.into_iter().chain(iterator_points) {
        graph
            .owned
            .entry(PointOwner::Object(owner))
            .or_default()
            .push(index);
    }
    let active_frames = frame_headers
        .iter()
        .filter_map(|(&id, &point)| {
            active_frame_keys
                .contains(&roles[point].0.key)
                .then_some(id)
        })
        .collect();
    let mut promise_points = promises::Index::select(
        &roles,
        &mut unresolved,
        &graph.objects,
        &frame_headers,
        &active_frames,
    );
    promise_points.values.retain(|_, (_, point)| {
        let valid = graph.promise_value_exists(*point, &roles);
        if !valid {
            unresolved[*point] = true;
        }
        valid
    });
    graph.promises = promise_points;
    for &point in finally_headers.values() {
        unresolved[point] = true;
    }
    for (point, (_, role, details)) in roles.iter().enumerate() {
        let PointRole::PromiseFinallyCapture { owner, .. } = role else {
            continue;
        };
        let slots = details.finally.expect("Promise finally capture metadata");
        let header = finally_headers.get(owner);
        let valid = header.is_some()
            && graph.compartments.contains(&slots.home().0)
            && match slots.capture {
                FinallyCapture::Wrapper {
                    callback,
                    constructor,
                    ..
                } => {
                    graph.promise_value(callback, ValueUse::Callable).is_some()
                        && graph
                            .promise_value(constructor, ValueUse::Object)
                            .is_some_and(|&value| {
                                view.get(roles[value].0).is_some_and(|bytes| {
                                    finally::check_constructor(bytes, &view).unwrap_or(false)
                                })
                            })
                }
                FinallyCapture::Continuation { original, .. } => {
                    graph.promise_value(original, ValueUse::Any).is_some()
                }
            };
        unresolved[point] = !valid;
        if let Some(&header) = header.filter(|_| valid) {
            unresolved[header] = false;
            graph
                .owned
                .entry(PointOwner::Object(*owner))
                .or_default()
                .push(point);
        }
    }
    graph.frame_ids = frame_headers;
    graph.capabilities = capabilities::select(
        &roles,
        &mut unresolved,
        |id| graph.compartments.contains(&id),
        |id, callable| {
            graph
                .promise_value(
                    id,
                    if callable {
                        ValueUse::Callable
                    } else {
                        ValueUse::Object
                    },
                )
                .is_some()
        },
        |id| graph.objects.get(&id).copied(),
    );
    for (owner, point) in graph.capabilities.owned.drain(..) {
        graph
            .owned
            .entry(PointOwner::Object(owner))
            .or_default()
            .push(point);
    }
    for (&id, &(_, point)) in &graph.promises.states {
        graph
            .owned
            .entry(PointOwner::Object(promises::promise_object(PromiseId(id))))
            .or_default()
            .push(point);
    }
    for (point, (_, role, _)) in roles.iter().enumerate() {
        match role {
            PointRole::PromiseState {
                state: PromiseState::Settled(completion),
                ..
            } => {
                unresolved[point] |= graph
                    .promise_value(completion_value(*completion), ValueUse::Any)
                    .is_none();
            }
            PointRole::PendingReaction { edges, .. } => {
                unresolved[point] |= edges.iter().any(|edge| match edge {
                    PointEdge::Compartment(id) => !graph.compartments.contains(&id.0),
                    PointEdge::PromiseCallable(id) => graph
                        .promise_value(ValueId(id.0), ValueUse::Callable)
                        .is_none(),
                    PointEdge::Capability(id) => !graph.capabilities.points.contains_key(&id.0),
                    PointEdge::ResumeFrame(id) => !graph.promises.resumes_at(*id, point),
                    _ => unreachable!("unexpected pending reaction edge"),
                });
            }
            _ => {}
        }
    }
    // A fresh async invocation allocates a unique capability, reply Promise,
    // and resolver gate. Even an unreached frame can conflict with an owner.
    let mut replies = HashSet::new();
    let mut result_claims = HashMap::new();
    let mut promise_claims = HashMap::new();
    let mut gate_claims = HashMap::new();
    let mut shared_replies = HashSet::new();
    let mut sites = HashMap::new();
    let mut site_cache = SiteCache::new();
    for (&id, &point) in &graph.frame_ids {
        let Some(FrameRecord::Header {
            layout,
            home,
            result,
            ..
        }) = &roles[point].2.frame
        else {
            unreachable!("frame index points to a header");
        };
        let verified = closures.get(&layout.callee).and_then(|&closure| {
            async_code::verify_site(layout, &roles[closure].1, &code_cache, &mut site_cache)
        });
        record_claim(&mut result_claims, result.0, point, &mut shared_replies);
        if let Some(reply) = graph.open_async_result(*result, *home) {
            record_claim(
                &mut promise_claims,
                reply.promise.0,
                point,
                &mut shared_replies,
            );
            record_claim(&mut gate_claims, reply.gate.0, point, &mut shared_replies);
            replies.insert(point);
        }
        unresolved[point] = verified.is_none()
            || graph.objects.get(&layout.callee) != Some(&ObjectKind::Function)
            || !graph.compartments.contains(&home.0)
            || globals.get(&home.0) != Some(&layout.global)
            || !graph.promises.resumes.contains_key(&id)
            || !replies.contains(&point);
        if let Some(verified) = verified {
            sites.insert(id, verified);
        }
    }
    for point in shared_replies {
        replies.remove(&point);
        unresolved[point] = true;
    }
    let verified_frames = sites
        .iter()
        .map(|(&id, (site, scopes, function))| (id, (site.as_ref(), *scopes, *function)))
        .collect();
    let mut frame_selected = super::async_slots::select(
        &roles,
        &graph.frame_ids,
        &frame_slots,
        &verified_frames,
        &mut unresolved,
        &graph.objects,
        |edge| graph.value_authority_exists(edge, &roles),
    );
    let restore_sites: Vec<_> = sites
        .into_iter()
        .filter_map(|(id, (site, _, _))| {
            let point = graph.frame_ids[&id];
            (!unresolved[point]).then_some((id, point, site))
        })
        .collect();
    for (id, point, site) in restore_sites {
        unresolved[point] =
            async_code::validate_restore(&mut view, ContinuationId(id), &site, &mut code_cache)
                .is_err();
    }
    while let Some(index) = roots.pop() {
        if core::mem::replace(&mut seen[index], true) {
            continue;
        }
        let (_, role, details) = &roles[index];
        let frame_record = &details.frame;
        if let Some(selected) = frame_selected.remove(&index) {
            roots.extend(selected);
        }
        if let Some(FrameRecord::Slot(slot)) = frame_record {
            for edge in async_slots::traversal_edges(slot, unresolved[index]) {
                unresolved[index] |= !graph.value_authority_exists(&edge, &roles)
                    || !graph.follow(&edge, &mut roots);
            }
            continue;
        }
        if let Some(companion) = &details.frame_companion {
            if let Some(edge) = companion.edge() {
                unresolved[index] |=
                    !graph.value_authority_exists(edge, &roles) || !graph.follow(edge, &mut roots);
            }
            continue;
        }
        if let Some(view) = details.view {
            if !unresolved[index] {
                unresolved[index] = !graph.follow(&PointEdge::Object(view.buffer), &mut roots);
            }
            continue;
        }
        let mut follow = |graph: &mut Graph<'_>, edge: &PointEdge| {
            if !graph.follow(edge, &mut roots) {
                unresolved[index] = true;
            }
        };
        match role {
            PointRole::NamedRoot(edges)
            | PointRole::StringProperty { edges, .. }
            | PointRole::ObjectCompanion { edges, .. }
            | PointRole::PromiseValue { edges, .. }
            | PointRole::PromiseFinallyCapture { edges, .. }
            | PointRole::OwnedBinding { edges, .. } => {
                for edge in edges {
                    follow(&mut graph, edge);
                }
            }
            PointRole::ForInCursor { edges, .. } => {
                for edge in edges {
                    if graph.value_authority_exists(edge, &roles) {
                        follow(&mut graph, edge);
                    }
                }
            }
            PointRole::PromiseCapability { .. } | PointRole::ResolverSlots { .. } => {
                if let Some(edges) = graph.capabilities.edges.remove(&index) {
                    for edge in &edges {
                        follow(&mut graph, edge);
                    }
                }
            }
            PointRole::AsyncFrameHeader(edges) => {
                let Some(FrameRecord::Header { frame, .. }) = frame_record else {
                    unreachable!("async frame header metadata is present");
                };
                for edge in edges {
                    match edge {
                        PointEdge::PendingReaction { .. }
                            if !graph.promises.resumes.contains_key(&frame.0) =>
                        {
                            continue
                        }
                        PointEdge::Capability(_) if !replies.contains(&index) => continue,
                        _ => follow(&mut graph, edge),
                    }
                }
            }
            PointRole::PromiseState { promise, state } => match state {
                PromiseState::Pending { .. } => {
                    if let Some(points) = graph.promises.pending.remove(&promise.0) {
                        roots.extend(points);
                    }
                }
                PromiseState::Settled(completion) => follow(
                    &mut graph,
                    &PointEdge::PromiseValue(completion_value(*completion)),
                ),
            },
            PointRole::PendingReaction { edges, .. } => {
                for edge in edges {
                    match edge {
                        PointEdge::ResumeFrame(id) if !graph.promises.resumes_at(*id, index) => {
                            continue;
                        }
                        PointEdge::Capability(_)
                            if !graph.promises.then_results.contains(&index) =>
                        {
                            continue;
                        }
                        _ => follow(&mut graph, edge),
                    }
                }
            }
            PointRole::ActiveAsyncRoot(edge) => follow(&mut graph, edge),
            PointRole::GlobalRegistration {
                compartment,
                global,
            } => {
                if !graph.compartments.contains(compartment) {
                    unresolved[index] = true;
                    continue;
                }
                follow(&mut graph, &PointEdge::Object(*global));
                follow(
                    &mut graph,
                    &PointEdge::Compartment(CompartmentId(*compartment)),
                );
            }
            PointRole::GuestRegistration {
                compartment,
                receiver,
            }
            | PointRole::GuestBrand {
                compartment,
                receiver,
                ..
            } => {
                let Some(global) = registration_agrees(*compartment, *receiver) else {
                    unresolved[index] = true;
                    continue;
                };
                if graph.objects.get(receiver) != Some(&ObjectKind::Ordinary)
                    || !graph.compartments.contains(compartment)
                {
                    unresolved[index] = true;
                    continue;
                }
                follow(&mut graph, &PointEdge::Object(*receiver));
                follow(&mut graph, &PointEdge::Object(global));
                follow(
                    &mut graph,
                    &PointEdge::Compartment(CompartmentId(*compartment)),
                );
            }
            PointRole::Admission {
                compartment,
                guest,
                source,
                artifact,
            } => {
                if code_cache
                    .get(artifact)
                    .is_none_or(|program| program.source_digest().as_ref() != Some(source))
                    || (*guest
                        && guests.get(compartment).is_none_or(|receiver| {
                            !graph.compartments.contains(compartment)
                                || graph.objects.get(receiver) != Some(&ObjectKind::Ordinary)
                                || registration_agrees(*compartment, *receiver).is_none()
                        }))
                {
                    unresolved[index] = true;
                    continue;
                }
                follow(&mut graph, &PointEdge::Artifact(*artifact));
                if *guest {
                    follow(
                        &mut graph,
                        &PointEdge::Compartment(CompartmentId(*compartment)),
                    );
                }
            }
            PointRole::Closure {
                callable,
                artifact,
                function,
                compartment,
                global,
                scopes,
            } => {
                if graph.objects.get(callable) != Some(&ObjectKind::Function)
                    || globals.get(compartment) != Some(global)
                    || function.checked_sub(1).is_none_or(|slot| {
                        code_cache
                            .get(artifact)
                            .is_none_or(|program| slot as usize >= program.functions().len())
                    })
                {
                    unresolved[index] = true;
                    continue;
                }
                follow(&mut graph, &PointEdge::Artifact(*artifact));
                follow(&mut graph, &PointEdge::Object(*global));
                follow(
                    &mut graph,
                    &PointEdge::Compartment(CompartmentId(*compartment)),
                );
                for scope in scopes {
                    follow(&mut graph, &PointEdge::Object(*scope));
                }
            }
            PointRole::MethodHome { callable, home } => {
                if graph.objects.get(callable) != Some(&ObjectKind::Function)
                    || graph.objects.get(home) != Some(&ObjectKind::Ordinary)
                {
                    unresolved[index] = true;
                    continue;
                }
                follow(&mut graph, &PointEdge::Object(*home));
            }
            PointRole::EndowmentHome { compartment, .. } => {
                follow(
                    &mut graph,
                    &PointEdge::Compartment(CompartmentId(*compartment)),
                );
            }
            _ => {}
        }
    }
    allocation::check(&roles, &mut unresolved);
    Ok(Reachability {
        reached: roles
            .iter()
            .zip(seen)
            .filter_map(|((key, _, _), yes)| yes.then_some(*key))
            .collect(),
        unresolved: roles
            .iter()
            .zip(unresolved)
            .filter_map(|((key, _, _), yes)| yes.then_some(*key))
            .collect(),
    })
}

#[derive(Default)]
struct Graph<'a> {
    owned: HashMap<PointOwner, Vec<usize>>,
    objects: HashMap<ObjectId, ObjectKind>,
    plain_functions: HashSet<ObjectId>,
    compartments: HashSet<u64>,
    endowments: HashMap<(ObjectId, u32), usize>,
    artifacts: HashMap<[u8; 32], usize>,
    frames: HashMap<(u8, &'a [u8]), usize>,
    frame_ids: HashMap<u64, usize>,
    promises: promises::Index,
    capabilities: capabilities::Index,
}

enum ValueUse {
    Any,
    Object,
    Callable,
}

fn completion_value(completion: Completion) -> ValueId {
    match completion {
        Completion::Fulfill(id) | Completion::Reject(id) => id,
    }
}

impl Graph<'_> {
    fn open_async_result(
        &self,
        result: CapabilityId,
        home: CompartmentId,
    ) -> Option<capabilities::OpenResult> {
        self.capabilities.open_at(result, home).filter(|reply| {
            matches!(
                self.promises.states.get(&reply.promise.0),
                Some((PromiseState::Pending { .. }, _))
            )
        })
    }

    fn endowment_index(&self, identity: ObjectId, tag: u32) -> Option<&usize> {
        self.plain_functions
            .contains(&identity)
            .then(|| self.endowments.get(&(identity, tag)))
            .flatten()
    }

    fn value_exists(&self, edge: &PointEdge) -> bool {
        match edge {
            PointEdge::Object(id) => self.objects.contains_key(id),
            PointEdge::Endowment { identity, tag } => {
                self.endowment_index(*identity, *tag).is_some()
            }
            PointEdge::Intrinsic(_) | PointEdge::WellKnownSymbol(_) => true,
            _ => unreachable!("Value carries only object and manifest references"),
        }
    }

    fn promise_value_exists(&self, point: usize, roles: &[InventoryPoint<'_>]) -> bool {
        let PointRole::PromiseValue { edges, .. } = &roles[point].1 else {
            unreachable!("Value index points to a Promise Value");
        };
        edges
            .iter()
            .all(|edge| self.value_authority_exists(edge, roles))
    }

    fn value_authority_exists(&self, edge: &PointEdge, roles: &[InventoryPoint<'_>]) -> bool {
        match edge {
            PointEdge::Endowment { identity, tag } => {
                self.endowment_index(*identity, *tag).is_some_and(|&home| {
                    matches!(roles[home].1, PointRole::EndowmentHome { compartment, .. }
                        if self.compartments.contains(&compartment))
                })
            }
            _ => self.value_exists(edge),
        }
    }

    fn promise_value(&self, id: ValueId, usage: ValueUse) -> Option<&usize> {
        let (kind, point) = self.promises.values.get(&id.0)?;
        let valid = match (usage, kind) {
            (ValueUse::Any, _) => true,
            (
                ValueUse::Object,
                promises::ValueKind::Object(_) | promises::ValueKind::Native { .. },
            ) => true,
            (ValueUse::Callable, promises::ValueKind::Object(object)) => {
                self.objects.get(object) == Some(&ObjectKind::Function)
            }
            (ValueUse::Callable, promises::ValueKind::Native { callable }) => *callable,
            _ => false,
        };
        valid.then_some(point)
    }

    fn follow(&mut self, edge: &PointEdge, queue: &mut Vec<usize>) -> bool {
        let owner = match edge {
            PointEdge::Object(id) if self.objects.contains_key(id) => PointOwner::Object(*id),
            PointEdge::Promise(promise) => {
                let object = promises::promise_object(*promise);
                if self.objects.get(&object) != Some(&ObjectKind::Promise) {
                    return false;
                }
                PointOwner::Object(object)
            }
            PointEdge::Endowment { identity, tag } => {
                let Some(&index) = self.endowment_index(*identity, *tag) else {
                    return false;
                };
                queue.push(index);
                PointOwner::Object(*identity)
            }
            PointEdge::Compartment(id) if self.compartments.contains(&id.0) => {
                PointOwner::Compartment(id.0)
            }
            PointEdge::Artifact(identity) => return enqueue(self.artifacts.get(identity), queue),
            PointEdge::AsyncFrame(key) => return enqueue(self.frames.get(&address(key)), queue),
            PointEdge::ResumeFrame(id) => return enqueue(self.frame_ids.get(&id.0), queue),
            PointEdge::PromiseValue(id) => {
                return enqueue(self.promise_value(*id, ValueUse::Any), queue)
            }
            PointEdge::PromiseCallable(id) => {
                return enqueue(self.promise_value(ValueId(id.0), ValueUse::Callable), queue)
            }
            PointEdge::Capability(id) => {
                return enqueue(self.capabilities.points.get(&id.0), queue)
            }
            PointEdge::ResolverGate(id) => {
                return enqueue(self.capabilities.gates.get(&id.0), queue)
            }
            PointEdge::PendingReaction { promise, index } => {
                return enqueue(self.promises.reactions.get(&(promise.0, *index)), queue)
            }
            PointEdge::Intrinsic(_) | PointEdge::WellKnownSymbol(_) => return true,
            _ => return false,
        };
        if let Some(points) = self.owned.remove(&owner) {
            queue.extend(points);
        }
        true
    }
}

fn record_claim(
    claims: &mut HashMap<u64, usize>,
    identity: u64,
    point: usize,
    shared: &mut HashSet<usize>,
) {
    if let Some(previous) = claims.insert(identity, point) {
        shared.extend([previous, point]);
    }
}

fn address(key: &PointKey) -> (u8, &[u8]) {
    (key.space as u8, &key.key)
}

fn enqueue(index: Option<&usize>, queue: &mut Vec<usize>) -> bool {
    if let Some(&index) = index {
        queue.push(index);
        true
    } else {
        false
    }
}
