//! Verify the lexical creation graph and physical scope projections for private names.

use std::collections::BTreeMap;

use pigiron_closure_record::MAX_CAPTURE_SCOPES;

use crate::compiler::{
    ClassElementIndexes, PrivateCapture, PrivateCaptureLink, PrivateFrameScopeLink, PrivateOwner,
    PrivateUse,
};

use crate::compiler::TransferKind;

#[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
use crate::compiler::{CapturePathLink, ScriptProfile};

use super::{ClassRole, Op, ScriptProgram, WireError, MAX_BYTES, MAX_OPS};

const MAX_LOCAL_SCOPES: usize = 256;

/// Scope numbers agree with the protected verifier's lexical anchors. The two
/// synthetic anchors follow the real instructions and denote parameter and
/// separate variable environments, respectively.
pub(super) struct LocalScopes {
    before: Vec<Option<usize>>,
    nodes: Vec<Option<LocalScope>>,
    parameters: bool,
}

#[derive(Clone, Copy)]
struct LocalScope {
    parent: Option<usize>,
    materialized: bool,
    depth: usize,
    materialized_depth: usize,
    materialized_parent: Option<usize>,
}

impl LocalScopes {
    pub(super) fn flow_anchor(&self, pc: usize) -> Option<usize> {
        self.before[pc].filter(|&id| id != self.before.len() || self.parameters)
    }

    fn open(
        &mut self,
        top: &mut Option<usize>,
        id: usize,
        materialized: bool,
    ) -> Result<(), WireError> {
        let parent = top.map(|id| self.nodes[id].unwrap());
        let depth = parent.map_or(1, |scope| scope.depth + 1);
        let materialized_depth =
            parent.map_or(0, |scope| scope.materialized_depth) + usize::from(materialized);
        // The inherited scope nesting bound excludes the parameter slot.
        if depth > MAX_LOCAL_SCOPES + 1 || self.nodes[id].is_some() {
            return Err(WireError::Bounds);
        }
        let materialized_parent = match parent {
            Some(scope) if scope.materialized => *top,
            Some(scope) => scope.materialized_parent,
            None => None,
        };
        self.nodes[id] = Some(LocalScope {
            parent: *top,
            materialized,
            depth,
            materialized_depth,
            materialized_parent,
        });
        *top = Some(id);
        Ok(())
    }

    fn pop(&self, top: &mut Option<usize>) -> Result<usize, WireError> {
        let id = top.ok_or(WireError::ControlFlow)?;
        *top = self.nodes[id].ok_or(WireError::ControlFlow)?.parent;
        Ok(id)
    }
}

fn lexical_scopes(
    program: &ScriptProgram,
    entry: usize,
    ops: &[Op],
) -> Result<LocalScopes, WireError> {
    let function = entry.checked_sub(1).map(|i| &program.functions()[i]);
    let formals = function.and_then(|f| f.formals);
    let mut scopes = LocalScopes {
        before: Vec::with_capacity(ops.len()),
        nodes: vec![None; ops.len() + 2],
        parameters: formals.is_some(),
    };
    let mut top = None;
    let script = entry == 0;
    let field = function.is_some_and(|f| f.class_role == Some(ClassRole::FieldInitializer));
    if !script && !field {
        scopes.open(&mut top, ops.len(), true)?;
    }
    let mut body = None;
    let regions = program.regions(entry);
    let mut false_sources = vec![None; ops.len()];
    for (pc, op) in ops.iter().enumerate() {
        // A classic lexical for loop has two mutually exclusive closers:
        // one refreshes the next iteration from the backedge, and the other
        // exits from the false arm. Code order already closed the first arm.
        if matches!(
            op,
            Op::LeaveScope | Op::ReceiveTransfer(_, TransferKind::Break)
        ) {
            if let Some(source) = false_sources[pc] {
                if let Some(close) = pc.checked_sub(2) {
                    if let (Op::LeaveScope, Op::Jump(refresh)) = (&ops[close], &ops[close + 1]) {
                        let refresh = *refresh as usize;
                        if refresh < source
                            && source < close
                            && matches!(ops.get(refresh), Some(Op::EnterScope(_)))
                            && scopes.before[close] == Some(refresh)
                            && scopes.before[source] == Some(refresh)
                            && scopes.nodes[refresh].unwrap().parent == top
                        {
                            top = Some(refresh);
                        }
                    }
                }
            }
        }
        scopes.before.push(top);
        if let Op::JumpIfFalse(target) = op {
            if let Some(source) = false_sources.get_mut(*target as usize) {
                *source = Some(pc);
            }
        }
        match op {
            Op::InstantiateBody(bindings, ..) => {
                if formals.is_some_and(|f| f.contains_expression) {
                    scopes.open(&mut top, ops.len() + 1, true)?;
                }
                // Script's verifier has a body anchor, but Script execution
                // uses global bindings and does not append any frame slot.
                scopes.open(&mut top, pc, !script && !field && !bindings.is_empty())?;
                body = Some(pc);
            }
            Op::EnterScope(bindings) => {
                scopes.open(&mut top, pc, !bindings.is_empty())?;
            }
            Op::CatchEntry(id) => {
                let region = regions.get(*id as usize).ok_or(WireError::ControlFlow)?;
                if region.binding.is_some() {
                    scopes.open(&mut top, pc, true)?;
                }
            }
            Op::EndPhase(id) => {
                let region = regions.get(*id as usize).ok_or(WireError::ControlFlow)?;
                if let Some(catch) = region.catch_entry {
                    if pc > catch && pc < region.finally_entry.unwrap_or(region.end) {
                        let binding = if region.patterned_catch {
                            Some(catch + 1)
                        } else {
                            region.binding.as_ref().map(|_| catch)
                        };
                        if let Some(binding) = binding {
                            if scopes.pop(&mut top)? != binding {
                                return Err(WireError::ControlFlow);
                            }
                        }
                    }
                }
            }
            Op::ClassBegin { .. } | Op::DerivedClassBegin { .. } => {
                scopes.open(&mut top, pc, true)?;
            }
            Op::ClassEnd => {
                let begin = scopes.pop(&mut top)?;
                if !matches!(
                    ops.get(begin),
                    Some(Op::ClassBegin { end, .. } | Op::DerivedClassBegin { end, .. })
                        if *end as usize == pc
                ) {
                    return Err(WireError::ControlFlow);
                }
            }
            Op::LeaveScope | Op::ForOfHeadName(_) => {
                let begin = scopes.pop(&mut top)?;
                if !matches!(ops.get(begin), Some(Op::EnterScope(_))) {
                    return Err(WireError::ControlFlow);
                }
            }
            _ => {}
        }
    }
    if body.is_none() || top != body {
        return Err(WireError::ControlFlow);
    }

    // Ordinary branches cannot enter or cross a lexical scope, even when
    // unreachable. Protected transfers carry their own verified trim target.
    for (pc, op) in ops.iter().enumerate() {
        if let Op::Jump(target)
        | Op::JumpIfFalse(target)
        | Op::JumpIfTrue(target)
        | Op::JumpIfNotNullish(target)
        | Op::LogicalMemberBranch { target, .. } = op
        {
            if scopes.before.get(*target as usize) != Some(&scopes.before[pc]) {
                return Err(WireError::ControlFlow);
            }
        }
    }
    Ok(scopes)
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct ScopeSite {
    entry: u32,
    anchor: usize,
    private_owner: Option<PrivateOwner>,
}

#[derive(Clone, Copy)]
struct CaptureNode {
    private_head: Option<usize>,
    count: usize,
}

#[derive(Default)]
struct CapturePaths {
    // Zero denotes the empty path; stored nodes start at one.
    nodes: Vec<CaptureNode>,
    ids: BTreeMap<(usize, ScopeSite), usize>,
    private_links: Vec<PrivateCaptureLink>,
    #[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
    lexical_links: Option<Vec<CapturePathLink>>,
}

impl CapturePaths {
    fn count(&self, path: usize) -> usize {
        if path == 0 {
            0
        } else {
            self.nodes[path - 1].count
        }
    }

    fn private_head(&self, path: usize) -> Option<usize> {
        path.checked_sub(1)
            .and_then(|index| self.nodes[index].private_head)
    }

    fn append(&mut self, parent: usize, site: ScopeSite) -> Result<usize, WireError> {
        if let Some(id) = self.ids.get(&(parent, site)) {
            return Ok(*id);
        }
        let count = self.count(parent).checked_add(1).ok_or(WireError::Bounds)?;
        if count > MAX_CAPTURE_SCOPES || self.nodes.len() == MAX_OPS {
            return Err(WireError::Bounds);
        }
        let mut private_head = self.private_head(parent);
        if let Some(owner) = site.private_owner {
            let next = self.private_links.len();
            if next == MAX_BYTES / std::mem::size_of::<PrivateCaptureLink>() {
                return Err(WireError::Bounds);
            }
            self.private_links.push(PrivateCaptureLink {
                capture: PrivateCapture {
                    owner,
                    position: count - 1,
                },
                parent: private_head,
            });
            private_head = Some(next);
        }
        let id = self.nodes.len() + 1;
        self.nodes.push(CaptureNode {
            private_head,
            count,
        });
        #[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
        if let Some(links) = &mut self.lexical_links {
            links.push(CapturePathLink {
                parent: (parent != 0).then_some(parent),
                position: count - 1,
                entry: site.entry,
                anchor: site.anchor,
            });
        }
        self.ids.insert((parent, site), id);
        Ok(id)
    }

    fn captures(&self, path: usize) -> impl Iterator<Item = PrivateCapture> + '_ {
        let mut head = self.private_head(path);
        std::iter::from_fn(move || {
            let link = self.private_links[head?];
            head = link.parent;
            Some(link.capture)
        })
    }
}

#[derive(Clone, Copy)]
struct Creation {
    child: usize,
    pc: usize,
    top: Option<usize>,
}

fn creation_sites(
    ops: &[Op],
    scopes: &LocalScopes,
    functions: usize,
    remaining_edges: &mut usize,
) -> Result<Vec<Creation>, WireError> {
    let mut creations = Vec::new();
    for (pc, op) in ops.iter().enumerate() {
        let mut add = |child: u32, pc: usize, top: Option<usize>| {
            let child = child as usize;
            if child == 0 || child > functions {
                return Err(WireError::Format);
            }
            *remaining_edges = remaining_edges.checked_sub(1).ok_or(WireError::Bounds)?;
            creations.push(Creation { child, pc, top });
            Ok(())
        };
        let top = scopes.before[pc];
        match op {
            Op::MakeFunction(child)
            | Op::ObjectLiteralMakeNamed(child)
            | Op::ClassFieldMakeNamed(child)
            | Op::ObjectLiteralMethod(child)
            | Op::ClassMethod {
                function: child, ..
            }
            | Op::ClassPrivateMethod {
                function: child, ..
            }
            | Op::ClassField {
                initializer: Some(child),
                ..
            }
            | Op::ClassPrivateField {
                initializer: Some(child),
                ..
            }
            | Op::ClassStaticBlock(child) => add(*child, pc, top)?,
            Op::InstantiateBody(_, hoisted, _) => {
                for (_, child) in hoisted {
                    add(*child, pc, Some(pc))?;
                }
            }
            Op::ClassBegin { constructor, .. } => {
                // The base class captures its own freshly opened scope.
                add(*constructor, pc, Some(pc))?;
            }
            Op::DerivedClassBegin {
                constructor,
                heritage,
                ..
            } => {
                // The derived class captures the same scope after heritage,
                // at which point that scope starts owning private names.
                let commit = *heritage as usize;
                if ops.get(commit) != Some(&Op::DerivedClassHeritage)
                    || scopes.before.get(commit) != Some(&Some(pc))
                {
                    return Err(WireError::ControlFlow);
                }
                add(*constructor, commit, Some(pc))?;
            }
            _ => {}
        }
    }
    Ok(creations)
}

fn private_op_name(op: &Op) -> Option<&[u16]> {
    match op {
        Op::PrivateGet(name)
        | Op::PrivateSet { name, .. }
        | Op::PrivateIn(name)
        | Op::PrivateUpdate { name, .. } => Some(name),
        _ => None,
    }
}

fn scope_owner(
    ops: &[Op],
    entry: u32,
    anchor: usize,
    pc: usize,
    names: &BTreeMap<PrivateOwner, BTreeMap<&[u16], u32>>,
) -> Option<PrivateOwner> {
    match ops.get(anchor)? {
        Op::ClassBegin { .. } => {}
        Op::DerivedClassBegin { heritage, .. } if pc >= *heritage as usize => {}
        _ => return None,
    }
    let owner = PrivateOwner {
        entry,
        opener: anchor,
    };
    names.contains_key(&owner).then_some(owner)
}

fn local_chain(scopes: &LocalScopes, mut top: Option<usize>) -> impl Iterator<Item = usize> + '_ {
    std::iter::from_fn(move || {
        let id = top?;
        top = scopes.nodes[id].unwrap().parent;
        Some(id)
    })
}

/// Share known materialized prefixes within this entry. Empty verifier
/// environments do not appear in the emitted index.
fn index_frame_scope(
    output: &mut Vec<PrivateFrameScopeLink>,
    scopes: &LocalScopes,
    known: &mut [Option<usize>],
    anchor: usize,
    base: usize,
    script: bool,
) -> Result<usize, WireError> {
    let mut needed = Vec::new();
    let mut head = None;
    let mut cursor = Some(anchor);
    while let Some(id) = cursor {
        if known[id].is_some() {
            head = known[id];
            break;
        }
        needed.push(id);
        cursor = scopes.nodes[id].unwrap().materialized_parent;
    }
    for id in needed.into_iter().rev() {
        let next = output.len();
        if next == MAX_BYTES / std::mem::size_of::<PrivateFrameScopeLink>() {
            return Err(WireError::Bounds);
        }
        let scope = scopes.nodes[id].unwrap();
        output.push(PrivateFrameScopeLink {
            // Script's body anchor has no corresponding frame slot.
            slot: base + scope.depth - 1 - usize::from(script),
            parent: head,
        });
        head = Some(next);
        known[id] = head;
    }
    head.ok_or(WireError::ControlFlow)
}

pub(super) fn index(
    program: &ScriptProgram,
    indexes: &mut ClassElementIndexes,
) -> Result<Vec<LocalScopes>, WireError> {
    if !program.profile().supports_private_class_elements() {
        return Ok(Vec::new());
    }

    let entries = program.functions().len() + 1;
    let mut scopes_by_entry = Vec::with_capacity(entries);
    let mut creations_by_entry = Vec::with_capacity(entries);
    let mut incoming = vec![0usize; entries];
    let bodies: Vec<_> = std::iter::once(program.ops())
        .chain(program.functions().iter().map(|entry| entry.ops.as_slice()))
        .collect();
    let mut remaining_edges = MAX_BYTES / std::mem::size_of::<Creation>();
    for (entry, ops) in bodies.iter().enumerate() {
        let scopes = lexical_scopes(program, entry, ops)?;
        let creations = creation_sites(ops, &scopes, entries - 1, &mut remaining_edges)?;
        for edge in &creations {
            incoming[edge.child] = incoming[edge.child]
                .checked_add(1)
                .ok_or(WireError::Bounds)?;
        }
        scopes_by_entry.push(scopes);
        creations_by_entry.push(creations);
    }

    let mut names = BTreeMap::new();
    for (&(entry, opener), plan) in &indexes.plans {
        if !plan.private_declarations.is_empty() {
            names.insert(
                PrivateOwner { entry, opener },
                plan.private_declarations
                    .iter()
                    .enumerate()
                    .map(|(ordinal, declaration)| (declaration.name.as_slice(), ordinal as u32))
                    .collect::<BTreeMap<_, _>>(),
            );
        }
    }
    let mut paths = CapturePaths::default();
    #[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
    if program
        .profile()
        .includes(ScriptProfile::FinalizationRegistry68)
    {
        paths.lexical_links = Some(Vec::new());
    }
    let mut capture_paths = vec![None; entries];
    capture_paths[0] = Some(0);
    let mut queue = vec![0];
    indexes.private_capture_heads.resize(entries, None);
    indexes.private_capture_counts.resize(entries, 0);

    // Process every syntactic edge. A target becomes eligible once all of
    // its creators agree. No unreachable entry can invent a lexical root.
    let mut seen = 0;
    while let Some(entry) = queue.pop() {
        seen += 1;
        let ops = bodies[entry];
        let scopes = &scopes_by_entry[entry];
        let path = capture_paths[entry].ok_or(WireError::Format)?;
        let inherited_count = paths.count(path);
        indexes.private_capture_counts[entry] = inherited_count;
        indexes.private_capture_heads[entry] = paths.private_head(path);
        let mut frame_links = vec![None; scopes.nodes.len()];
        for (pc, op) in ops.iter().enumerate() {
            let Some(name) = private_op_name(op) else {
                continue;
            };
            let mut selected = None;
            for anchor in local_chain(scopes, scopes.before[pc]) {
                if let Some(owner) = scope_owner(ops, entry as u32, anchor, pc, &names) {
                    if let Some(&ordinal) = names[&owner].get(name) {
                        let scope = scopes.nodes[anchor].unwrap();
                        let local_scope = index_frame_scope(
                            &mut indexes.private_frame_scope_links,
                            scopes,
                            &mut frame_links,
                            anchor,
                            inherited_count,
                            entry == 0,
                        )?;
                        selected = Some(PrivateUse {
                            owner,
                            capture: inherited_count + scope.materialized_depth - 1,
                            frame_slot: indexes.private_frame_scope_links[local_scope].slot,
                            ordinal,
                            local_scope: Some(local_scope),
                        });
                        break;
                    }
                }
            }
            let use_site = selected
                .or_else(|| {
                    paths.captures(path).find_map(|capture| {
                        let ordinal = *names[&capture.owner].get(name)?;
                        Some(PrivateUse {
                            owner: capture.owner,
                            capture: capture.position,
                            frame_slot: capture.position,
                            ordinal,
                            local_scope: None,
                        })
                    })
                })
                .ok_or(WireError::Format)?;
            indexes.private_uses.insert((entry as u32, pc), use_site);
        }

        // Compare the resolved lexical authorities before protected-flow
        // reachability. Equal spellings alone cannot certify a private arm.
        for (pc, op) in ops.iter().enumerate() {
            let Op::LogicalMemberBranch {
                mode: 6..=8,
                target,
            } = op
            else {
                continue;
            };
            let authority = |pc: usize| {
                pc.checked_sub(1)
                    .and_then(|access| indexes.private_uses.get(&(entry as u32, access)))
                    .map(|site| (site.owner, site.ordinal))
            };
            let producer = authority(pc).ok_or(WireError::ControlFlow)?;
            if authority(*target as usize) != Some(producer) {
                return Err(WireError::ControlFlow);
            }
        }

        for &edge in &creations_by_entry[entry] {
            let local: Vec<_> = local_chain(scopes, edge.top).collect();
            let mut child_path = path;
            for anchor in local.into_iter().rev() {
                if scopes.nodes[anchor].unwrap().materialized {
                    child_path = paths.append(
                        child_path,
                        ScopeSite {
                            entry: entry as u32,
                            anchor,
                            private_owner: scope_owner(ops, entry as u32, anchor, edge.pc, &names),
                        },
                    )?;
                }
            }
            if program.functions()[edge.child - 1].has_self_binding {
                child_path = paths.append(
                    child_path,
                    ScopeSite {
                        entry: edge.child as u32,
                        anchor: usize::MAX,
                        private_owner: None,
                    },
                )?;
            }
            if capture_paths[edge.child]
                .replace(child_path)
                .is_some_and(|old| old != child_path)
            {
                return Err(WireError::Format);
            }
            incoming[edge.child] -= 1;
            if incoming[edge.child] == 0 {
                queue.push(edge.child);
            }
        }
    }
    if seen != entries {
        return Err(WireError::Format);
    }
    #[cfg(all(feature = "gc-queries", not(target_arch = "wasm32")))]
    if let Some(links) = paths.lexical_links {
        indexes.capture_path_heads = capture_paths
            .into_iter()
            .map(|path| path.filter(|&id| id != 0))
            .collect();
        indexes.capture_path_links = links;
    }
    indexes.private_capture_links = paths.private_links;
    Ok(scopes_by_entry)
}

#[cfg(all(test, feature = "gc-queries", not(target_arch = "wasm32")))]
mod capture_path_tests {
    use super::super::{compile_artifact_for_profile, load_for_profile};
    use super::*;

    fn verified(source: &str, profile: ScriptProfile) -> ScriptProgram {
        let artifact = compile_artifact_for_profile(source, profile).unwrap();
        load_for_profile(artifact.bytes(), profile).unwrap()
    }

    #[test]
    fn shared_capture_links_preserve_physical_positions_and_only_declared_names() {
        let source = r#"
            const root = (function outer(parameter) {
                const shadow = {};
                {
                    let shadow = {}, other;
                    return [() => [shadow, other, parameter, globalName], () => shadow,
                            function inner() { return shadow; }];
                }
            })();
        "#;
        let program = verified(source, ScriptProfile::FinalizationRegistry68);
        let arrows: Vec<_> = program
            .functions()
            .iter()
            .enumerate()
            .filter_map(|(index, function)| function.is_arrow.then_some(index as u32 + 1))
            .collect();
        let [first, second] = arrows.as_slice() else {
            panic!("fixture must contain two arrows");
        };
        let shared = program.capture_path_head(*first).unwrap();
        assert_eq!(program.capture_path_head(*second), Some(shared));
        let inner = program
            .functions()
            .iter()
            .position(|function| function.name.iter().copied().eq("inner".encode_utf16()))
            .unwrap();
        let own = program.capture_path_head(inner as u32 + 1).unwrap();
        assert_eq!(
            program.capture_path_link(own),
            Some((Some(shared), 4, &[][..]))
        );

        let mut links = Vec::new();
        let mut current = Some(shared);
        while let Some(id) = current {
            let (parent, position, bindings) = program.capture_path_link(id).unwrap();
            links.push((
                position,
                bindings
                    .iter()
                    .map(|binding| (binding.name.as_str(), binding.mutable))
                    .collect::<Vec<_>>(),
            ));
            current = parent;
        }
        assert_eq!(
            links,
            [
                (3, vec![("shadow", true), ("other", true)]),
                (2, vec![("shadow", false)]),
                (1, vec![]),
                (0, vec![]),
            ]
        );
        assert_eq!(program.capture_path_head(0), None);
        assert_eq!(program.capture_path_head(u32::MAX), None);
        assert_eq!(program.capture_path_link(0), None);
        assert_eq!(program.capture_path_link(usize::MAX), None);

        let prior = verified(source, ScriptProfile::PrivateClassElements);
        assert_eq!(prior.capture_path_head(*first), None);
        assert_eq!(prior.capture_path_link(shared), None);
    }

    #[test]
    fn derived_parameter_scope_occupies_its_slot_without_declaration_claims() {
        let program = verified(
            "class Base {} class Derived extends Base { constructor() {
                const key = 1;
                const read = () => [this, key];
                super();
            } }",
            ScriptProfile::FinalizationRegistry68,
        );
        let arrow = program
            .functions()
            .iter()
            .position(|entry| entry.captures_derived_receiver)
            .unwrap();
        let head = program.capture_path_head(arrow as u32 + 1).unwrap();
        let (parent, slot, bindings) = program.capture_path_link(head).unwrap();
        assert_eq!(slot, 2);
        assert!(bindings
            .iter()
            .map(|binding| binding.name.as_str())
            .eq(["key", "read"]));
        let (class, slot, bindings) = program.capture_path_link(parent.unwrap()).unwrap();
        assert_eq!((slot, bindings), (1, &[][..]));
        assert_eq!(
            program.capture_path_link(class.unwrap()),
            Some((None, 0, &[][..]))
        );
    }
}
