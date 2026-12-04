//! Native backend parity for supplied typed projection facts.
#![forbid(unsafe_code)]
#![cfg(all(
    feature = "native-sqlite",
    feature = "gc-queries",
    not(target_arch = "wasm32")
))]

use std::collections::BTreeSet;

use pigiron::{
    heap::{DynamicSymbolId, ObjectId},
    sqlite::ephemeron::Workspace as SqliteWorkspace,
    store::{
        ephemeron::{Budget, Progress, SnapshotId, Workspace as MemoryWorkspace, ADVANCING_BUDGET},
        finalization_inventory::{
            marker::{FrozenGraph, GraphBuilder},
            LocalNode,
        },
        StoreErrorKind,
    },
};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const BINDING: SnapshotId = SnapshotId([0x37; 32]);

fn object(number: u64) -> LocalNode {
    LocalNode::Object(ObjectId::from_bytes(number.to_be_bytes()))
}

fn symbol(number: u64) -> LocalNode {
    LocalNode::DynamicSymbol(DynamicSymbolId::new(number).unwrap())
}

fn builder(sqlite: bool) -> GraphBuilder {
    if sqlite {
        GraphBuilder::sqlite(BINDING).unwrap()
    } else {
        GraphBuilder::new(BINDING)
    }
}

struct TypedFacts {
    nodes: Vec<LocalNode>,
    roots: Vec<LocalNode>,
    strong: Vec<(LocalNode, LocalNode)>,
    weak: Vec<(LocalNode, LocalNode, LocalNode)>,
}

impl TypedFacts {
    fn fixture() -> Self {
        let owner = object(7);
        let key = symbol(7);
        let registry = object(8);
        let held = symbol(8);
        let callback = LocalNode::ByteOut {
            authority: ObjectId::from_bytes(7_u64.to_be_bytes()),
            operation: 1,
        };
        let inert_callback = LocalNode::ByteOut {
            authority: ObjectId::from_bytes(7_u64.to_be_bytes()),
            operation: 2,
        };
        let code = LocalNode::Artifact([255; 32]);
        let mut other_code = [255; 32];
        other_code[0] = 3;
        let other_code = LocalNode::Artifact(other_code);
        let compartment = LocalNode::Compartment(7);
        let handler = LocalNode::InternalHandler(ObjectId::from_bytes(9_u64.to_be_bytes()));
        let continuation = LocalNode::Continuation(9);
        let promise = LocalNode::PromiseValue(9);
        let key_in_manifest = LocalNode::WellKnownSymbol("iterator");
        let intrinsic = LocalNode::Intrinsic("Object");
        let dead_key = symbol(10);
        let dead_value = object(10);
        Self {
            // Establish a reproducible interleaved typed map. Several identities
            // share a payload, and the artifact digests share their low 31 bytes.
            nodes: vec![
                owner,
                key,
                registry,
                held,
                callback,
                inert_callback,
                code,
                other_code,
                compartment,
                handler,
                continuation,
                promise,
                key_in_manifest,
                intrinsic,
                dead_key,
                dead_value,
            ],
            roots: vec![owner, key, key_in_manifest],
            strong: vec![
                (registry, held),
                (registry, callback),
                (callback, code),
                (callback, compartment),
                (dead_value, dead_key),
                (continuation, promise),
            ],
            weak: vec![
                (owner, key, registry),
                (owner, key, registry),
                (owner, held, handler),
                (owner, key_in_manifest, intrinsic),
                (handler, handler, continuation),
                (owner, dead_key, dead_value),
            ],
        }
    }

    fn build(&self, sqlite: bool) -> FrozenGraph {
        let mut graph = builder(sqlite);
        for &node in &self.nodes {
            graph.add_node(node).unwrap();
        }
        for &root in &self.roots {
            graph.add_root(root).unwrap();
        }
        for &(source, target) in &self.strong {
            graph.add_strong(source, target).unwrap();
        }
        for &(owner, key, value) in &self.weak {
            graph.add_ephemeron(owner, key, value).unwrap();
        }
        graph.freeze().unwrap()
    }

    fn closure(&self) -> BTreeSet<LocalNode> {
        let mut live: BTreeSet<_> = self.roots.iter().copied().collect();
        loop {
            let before = live.len();
            for &(from, to) in &self.strong {
                if live.contains(&from) {
                    live.insert(to);
                }
            }
            for &(owner, key, value) in &self.weak {
                if live.contains(&owner) && live.contains(&key) {
                    live.insert(value);
                }
            }
            if before == live.len() {
                return live;
            }
        }
    }

    fn expected_steps(&self, live: &BTreeSet<LocalNode>) -> usize {
        let edges = self.strong.iter().copied().collect::<BTreeSet<_>>();
        let active_edges = edges.iter().filter(|(from, _)| live.contains(from)).count();
        let mut incidence = BTreeSet::new();
        for &(owner, key, _) in &self.weak {
            for guard in [owner, key] {
                if live.contains(&guard) {
                    incidence.insert((guard, owner, key));
                }
            }
        }
        self.roots.len() + active_edges + incidence.len() + 3 * live.len() + 2
    }
}

#[test]
fn typed_projections_and_mark_workspaces_agree_on_every_transition_across_reopen() {
    let facts = TypedFacts::fixture();
    let oracle = facts.closure();
    let steps = facts.expected_steps(&oracle);
    let memory_graph = facts.build(false);
    let sqlite_graph = facts.build(true);

    let ids: BTreeSet<_> = facts
        .nodes
        .iter()
        .map(|&name| memory_graph.resolve(name).unwrap())
        .collect();
    assert_eq!(ids.len(), facts.nodes.len());
    for &name in &facts.nodes {
        let id = memory_graph.resolve(name).unwrap();
        assert_eq!(sqlite_graph.resolve(name), Some(id));
        assert_eq!(memory_graph.identify(id), Some(name));
        assert_eq!(sqlite_graph.identify(id), Some(name));
    }
    assert_eq!(memory_graph.resolve(object(9)), None);
    assert_eq!(sqlite_graph.resolve(object(9)), None);

    let sqlite_memory_file = cold::Fixture::new();
    let sqlite_sqlite_file = cold::Fixture::new();
    let memory_path = sqlite_memory_file.path();
    let sqlite_path = sqlite_sqlite_file.path();
    drop(SqliteWorkspace::initialize(&memory_path, BINDING).unwrap());
    drop(SqliteWorkspace::initialize(&sqlite_path, BINDING).unwrap());
    let mut memory_memory = MemoryWorkspace::new(BINDING);
    let mut memory_sqlite = MemoryWorkspace::new(BINDING);

    for index in 1..=steps {
        let mut sqlite_memory = SqliteWorkspace::open(&memory_path, BINDING).unwrap();
        let mut sqlite_sqlite = SqliteWorkspace::open(&sqlite_path, BINDING).unwrap();
        // Rebuild both source types from the original fact stream. Every persisted
        // SQLite cursor must use the same IDs in the new projection.
        let rebuilt_memory = facts.build(false);
        let rebuilt_sqlite = facts.build(true);
        for (before, after) in [
            (&memory_graph, &rebuilt_memory),
            (&sqlite_graph, &rebuilt_sqlite),
        ] {
            for &name in &facts.nodes {
                assert_eq!(before.resolve(name), after.resolve(name));
            }
        }
        let root = memory_graph.resolve(object(7)).unwrap();
        assert_eq!(memory_memory.membership(BINDING, root).unwrap(), None);
        assert_eq!(memory_sqlite.membership(BINDING, root).unwrap(), None);
        assert_eq!(sqlite_memory.membership(BINDING, root).unwrap(), None);
        assert_eq!(sqlite_sqlite.membership(BINDING, root).unwrap(), None);

        // Try a short grant before advancing the remounted incidence cursor.
        for budget in [
            Budget {
                record_operations: 0,
                logical_bytes: 0,
            },
            ADVANCING_BUDGET,
        ] {
            let baseline = memory_memory.step(BINDING, &mut &memory_graph, budget);
            assert_eq!(
                memory_sqlite.step(BINDING, &mut &sqlite_graph, budget),
                baseline
            );
            assert_eq!(
                sqlite_memory
                    .step(BINDING, &mut &rebuilt_memory, budget)
                    .unwrap(),
                baseline
            );
            assert_eq!(
                sqlite_sqlite
                    .step(BINDING, &mut &rebuilt_sqlite, budget)
                    .unwrap(),
                baseline
            );
            let progress = if budget.record_operations == 0 {
                assert_eq!(baseline.work.record_operations, 0);
                assert_eq!(baseline.work.logical_bytes, 0);
                Progress::Deferred
            } else if index == steps {
                Progress::Complete
            } else {
                Progress::More
            };
            assert_eq!(baseline.progress.unwrap(), progress, "step {index}");
        }
    }

    let sqlite_memory = SqliteWorkspace::open(&memory_path, BINDING).unwrap();
    let sqlite_sqlite = SqliteWorkspace::open(&sqlite_path, BINDING).unwrap();
    for &name in &facts.nodes {
        let id = memory_graph.resolve(name).unwrap();
        let expected = Some(oracle.contains(&name));
        assert_eq!(
            memory_memory.membership(BINDING, id).unwrap(),
            expected,
            "{name:?}"
        );
        assert_eq!(
            memory_sqlite.membership(BINDING, id).unwrap(),
            expected,
            "{name:?}"
        );
        assert_eq!(
            sqlite_memory.membership(BINDING, id).unwrap(),
            expected,
            "{name:?}"
        );
        assert_eq!(
            sqlite_sqlite.membership(BINDING, id).unwrap(),
            expected,
            "{name:?}"
        );
    }
}

#[test]
fn conflicting_values_for_one_typed_weak_map_key_poison_both_projections() {
    for sqlite in [false, true] {
        let mut graph = builder(sqlite);
        let (owner, key) = (object(7), symbol(7));
        graph.add_ephemeron(owner, key, object(8)).unwrap();
        graph.add_ephemeron(owner, key, object(8)).unwrap();
        // The numeric payload differs neither between the two guards nor
        // between the two candidate values. Their namespaces still differ.
        let error = graph.add_ephemeron(owner, key, symbol(8)).unwrap_err();
        assert_eq!(error.kind, StoreErrorKind::Corrupt);
        assert_eq!(graph.add_root(owner).unwrap_err(), error);
        assert_eq!(graph.freeze().err().unwrap(), error);
    }
}

#[test]
fn private_handler_and_ordinary_object_aliases_poison_both_projections_in_either_order() {
    let shared = ObjectId::from_bytes(99_u64.to_be_bytes());
    let object = LocalNode::Object(shared);
    let handler = LocalNode::InternalHandler(shared);
    for sqlite in [false, true] {
        for (first, second) in [(object, handler), (handler, object)] {
            let mut graph = builder(sqlite);
            graph.add_node(first).unwrap();
            let error = graph.add_strong(first, second).unwrap_err();
            assert_eq!(error.kind, StoreErrorKind::Corrupt);
            assert_eq!(graph.add_node(first).unwrap_err(), error);
            assert_eq!(graph.freeze().err().unwrap(), error);
        }
    }
}
