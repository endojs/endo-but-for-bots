//! Positive traversal of an already collected, coherent native point inventory.

use std::collections::{HashMap, HashSet};

use pigiron_promise_jobs::CompartmentId;

use super::{
    bytes::PAGE_BYTES, classify_point_impl, corrupt, iterators, map, AsyncSlotEncoding,
    FrameRecord, ObjectId, ObjectKind, PointDetails, PointEdge, PointKey, PointOwner, PointRole,
    StoreError,
};
use crate::store::{incompatible_format, OBJECT_METHODS_FORMAT};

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
    let mut keys = HashSet::new();
    let mut graph = Graph::default();
    let mut programs = HashMap::new();
    let mut globals = HashMap::new();
    let mut guests = HashMap::new();
    let mut brands = HashMap::new();
    let mut frame_headers = HashMap::new();
    let mut frame_slots = HashMap::<u64, Vec<usize>>::new();
    let mut buffers = HashMap::new();
    let mut roles = Vec::new();
    let mut roots = Vec::new();
    for (key, bytes) in points {
        if !keys.insert(address(key)) {
            return Err(corrupt("duplicate inventory point"));
        }
        let mut details = PointDetails::default();
        let role = classify_point_impl(format, key, bytes, Some(&mut details))?;
        let index = roles.len();
        let owner = match &role {
            PointRole::NamedRoot(_)
            | PointRole::ActiveAsyncRoot(_)
            | PointRole::ObjectAllocationFloor(_)
            | PointRole::CompartmentAllocationFrontier(_)
            | PointRole::Admission { .. } => {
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
            }
            | PointRole::Closure {
                callable: owner, ..
            } => Some(PointOwner::Object(*owner)),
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
            PointRole::Artifact {
                identity,
                source,
                functions,
            } => {
                programs.insert(*identity, (*source, *functions));
                graph.artifacts.insert(*identity, index);
                None
            }
            PointRole::AsyncFrameHeader(_)
            | PointRole::BinaryPage { .. }
            | PointRole::Unclassified => None,
        };
        match &details.frame {
            Some(FrameRecord::Header { frame, .. }) => {
                graph.frames.insert(address(key), index);
                frame_headers.insert(frame.0, index);
            }
            Some(FrameRecord::Slot { frame, .. }) => {
                frame_slots.entry(frame.0).or_default().push(index);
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
            let marker = [b"script-global-identity/".as_slice(), &global.to_bytes()].concat();
            (keys.contains(&(crate::store::Space::Root as u8, marker.as_slice()))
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
        unresolved[index] = match &details.frame {
            Some(FrameRecord::Slot {
                frame,
                index,
                encoding,
                ..
            }) => !frame_headers
                .get(&frame.0)
                .is_some_and(|&header| slot_fits_header(*index, *encoding, &roles[header].2.frame)),
            _ => match role {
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
                PointRole::Unclassified | PointRole::AsyncFrameHeader(_) => true,
                _ => details.view.is_some_and(|view| {
                    !buffers
                        .get(&view.buffer)
                        .is_some_and(|&length| view.fits_buffer(length))
                }),
            },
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
    while let Some(index) = roots.pop() {
        if core::mem::replace(&mut seen[index], true) {
            continue;
        }
        let (_, role, details) = &roles[index];
        let frame_record = &details.frame;
        if let Some(FrameRecord::Slot { encoding, edge, .. }) = frame_record {
            if let Some(edge) = edge {
                let invalid_scope = *encoding == AsyncSlotEncoding::Scope
                    && !matches!(edge, PointEdge::Object(scope)
                        if graph.objects.get(scope) == Some(&ObjectKind::Ordinary));
                unresolved[index] = invalid_scope || !graph.follow(edge, &mut roots);
            }
            continue;
        }
        if let Some(FrameRecord::Header { frame, .. }) = frame_record {
            if let Some(slots) = frame_slots.remove(&frame.0) {
                roots.extend(slots.into_iter().filter(|&slot| !unresolved[slot]));
            }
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
            | PointRole::AsyncFrameHeader(edges)
            | PointRole::StringProperty { edges, .. }
            | PointRole::ObjectCompanion { edges, .. }
            | PointRole::OwnedBinding { edges, .. } => {
                for edge in edges {
                    follow(&mut graph, edge);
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
                if programs
                    .get(artifact)
                    .is_none_or(|(encoded, _)| encoded != source)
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
                        programs
                            .get(artifact)
                            .is_none_or(|(_, count)| slot as usize >= *count)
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
}

impl Graph<'_> {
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

    fn follow(&mut self, edge: &PointEdge, queue: &mut Vec<usize>) -> bool {
        let owner = match edge {
            PointEdge::Object(id) if self.objects.contains_key(id) => PointOwner::Object(*id),
            PointEdge::Promise(promise) => {
                let object = ObjectId::from_bytes(promise.0.to_be_bytes());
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
            PointEdge::Intrinsic(_) | PointEdge::WellKnownSymbol(_) => return true,
            _ => return false,
        };
        if let Some(points) = self.owned.remove(&owner) {
            queue.extend(points);
        }
        true
    }
}

fn slot_fits_header(index: u32, encoding: AsyncSlotEncoding, header: &Option<FrameRecord>) -> bool {
    let Some(FrameRecord::Header {
        scope_count,
        operand_count,
        saved_completion_count,
        ..
    }) = header
    else {
        unreachable!("frame headers are indexed by continuation identity");
    };
    if encoding == AsyncSlotEncoding::Scope {
        return index < *scope_count;
    }
    let first_saved = 2 + operand_count;
    if index >= first_saved + saved_completion_count {
        return false;
    }
    let optional = index == 1 || index >= first_saved;
    match encoding {
        AsyncSlotEncoding::Scope => unreachable!(),
        AsyncSlotEncoding::EmptyValue => true,
        AsyncSlotEncoding::RequiredValue => !optional,
        AsyncSlotEncoding::PresentOptionalValue => optional,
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
