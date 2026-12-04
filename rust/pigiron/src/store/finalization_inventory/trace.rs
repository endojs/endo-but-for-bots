//! Differential test driver. This only computes membership in a fixture's
//! projected graph. No frozen store proof or negative evidence escapes it.
use std::{collections::BTreeMap, num::NonZeroU64};

use pigiron_ephemeron_mark::{Progress, ADVANCING_BUDGET};

use super::{
    local_references,
    marker::{GraphBuilder, Probe},
    problem, Budget, FinalizationInventorySource, InventoryCursor, InventoryResult, LocalFact,
    LocalNode, PointKey, StoreError, StoreErrorKind,
};
use crate::heap::finalization_reachability::{
    async_relationships, async_sites, authority, collections, decode_point, promise_relationships,
    relationships::{Image, Joined},
};
use crate::{
    compiler::{ScriptProfile, ScriptProgram},
    program_wire::load_for_profile,
    store::Space,
};
use LocalNode::Object;

type CodeIndex = BTreeMap<[u8; 32], Option<InventoryCursor>>;

/// Keep the predecessor for each Code address instead of caching all programs.
/// The same live view must still produce that address and content digest.
fn read_code(
    source: &impl FinalizationInventorySource,
    grant: Budget,
    index: &CodeIndex,
    artifact: [u8; 32],
) -> Result<ScriptProgram, StoreError> {
    let preceding = index
        .get(&artifact)
        .ok_or_else(|| corrupt("missing suspension Code"))?;
    let read = source.next_point(preceding.as_ref(), grant);
    assert!(read.work.record_operations <= grant.record_operations);
    assert!(read.work.logical_bytes <= grant.logical_bytes);
    let InventoryResult::Point { cursor, value } = read.outcome? else {
        return Err(corrupt("unavailable suspension Code"));
    };
    if cursor.key().space != Space::Code || cursor.key().key.as_slice() != artifact {
        return Err(corrupt("wrong suspension Code address"));
    }
    let program = load_for_profile(&value, ScriptProfile::FinalizationRegistry68)
        .map_err(|_| corrupt("invalid suspension Code"))?;
    if program.identity() != Some(artifact) {
        return Err(corrupt("wrong suspension Code identity"));
    }
    Ok(program)
}

#[derive(Default)]
struct Fixture {
    weak: Image,
    authority: authority::Image,
    frames: async_relationships::Image,
    sites: async_sites::Image,
    scheduler: promise_relationships::Image,
    graph: GraphBuilder,
    cells: BTreeMap<NonZeroU64, (LocalNode, LocalNode)>,
    collections: collections::Image,
}

fn corrupt(reason: &'static str) -> StoreError {
    problem(StoreErrorKind::Corrupt, reason)
}

impl Fixture {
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
        self.authority.observe(key, value)?;
        self.scheduler.observe(key, value)?;
        self.frames.observe(key, value)?;
        self.sites.observe(key, value)?;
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
                LocalFact::AsyncSlot { .. }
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

/// Read a known small guest fixture. Only source reads and marker steps have
/// grants here. Construction is test setup and has no production work budget.
pub(crate) fn witnesses(
    source: &impl FinalizationInventorySource,
    grant: Budget,
) -> Result<Vec<(bool, bool)>, StoreError> {
    let mut fixture = Fixture::default();
    let mut code_index = CodeIndex::new();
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
                if next.key().space == Space::Code {
                    let digest = next
                        .key()
                        .key
                        .as_slice()
                        .try_into()
                        .map_err(|_| corrupt("invalid Code address"))?;
                    if code_index.insert(digest, cursor.take()).is_some() {
                        return Err(corrupt("duplicate Code address"));
                    }
                }
                cursor = Some(next);
            }
            InventoryResult::Exhausted => break,
            InventoryResult::Deferred => panic!("fixture exceeds its read grant"),
        }
    }
    let mut after = None;
    while let Some(index) = fixture.authority.next_key(after) {
        fixture.authority.verify(index)?;
        after = Some(index);
    }
    let mut after = None;
    while let Some(key) = fixture.weak.next_key(after) {
        fixture.join(fixture.weak.verify(key)?)?;
        after = Some(key);
    }
    let mut after = None;
    while let Some(index) = fixture.collections.next_key(after) {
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
        after = Some(index);
    }
    let mut after = None;
    while let Some(index) = fixture.scheduler.next_key(after) {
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
            promise_relationships::Joined::NeedsInternalHandlers { .. } => {
                return Err(problem(
                    StoreErrorKind::UnsupportedFormat,
                    "internal handler outside fixture",
                ));
            }
        }
        after = Some(index);
    }
    let mut after = None;
    while let Some(index) = fixture.frames.next_key(after) {
        match fixture.frames.verify(index)? {
            async_relationships::Joined::NoEdges => {}
            async_relationships::Joined::NeedsSite {
                header,
                continuation,
            } => {
                let home = header.home.0;
                fixture
                    .scheduler
                    .require_open_result(header.result.0, home)?;
                if fixture.authority.require_compartment(home)? != header.global {
                    return Err(corrupt("wrong suspended function global"));
                }
                let code = fixture.authority.require_grant(home, header.artifact)?;
                let program = read_code(source, grant, &code_index, header.artifact)?;
                if program.source_digest() != Some(code.source) {
                    return Err(corrupt("wrong suspension Code source"));
                }
                fixture.sites.verify(continuation, header, &program)?;
            }
            async_relationships::Joined::NeedsAsyncGeneratorOwner { .. } => {
                return Err(problem(
                    StoreErrorKind::UnsupportedFormat,
                    "unverified generator resume",
                ));
            }
        }
        after = Some(index);
    }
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
