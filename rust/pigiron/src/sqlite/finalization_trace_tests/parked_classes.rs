//! Differential native projection checks for suspended and abandoned class plans.

use std::collections::BTreeMap;

use super::*;
use crate::{
    heap::{
        classes::{
            class_builder_key, class_builder_owner_key, class_constructor_key, ClassBuilder,
            ClassBuilderOwner, ClassConstructor, ClassLifecycle, CLASS_BUILDER_PREFIX,
        },
        derived::{
            derived_heritage_key, derived_heritage_owner_key, SavedHeritage,
            DERIVED_HERITAGE_PREFIX,
        },
        private_classes::{
            decode_private_class_method_key, PrivateClassScope, PRIVATE_CLASS_METHOD_PREFIX,
            PRIVATE_CLASS_SCOPE_PREFIX,
        },
        ObjectId,
    },
    store::{
        finalization_inventory::{
            local_references, LocalFact, LocalNode, PathEvidence, Projection, ProjectionProgress,
        },
        Change, PointKey, Space, StoreErrorKind,
    },
};

const SUSPENDED: &str = r#"
    const observer = new FinalizationRegistry(() => {});
    let resolveHeritage;
    let syncKey = Symbol();
    let asyncKey = Symbol();
    observer.register(syncKey, undefined);
    observer.register(asyncKey, undefined);
    class Base {}
    const gate = new Promise(resolve => { resolveHeritage = resolve; });
    (async function () {
        class Waiting extends (await gate, Base) {}
    })();
    function* generate() {
        return class Generated {
            [syncKey] = 1;
            [(class Nested { [yield 1]() {} }, 'nested')]() {}
        };
    }
    async function* queue() {
        return class Queued {
            [asyncKey] = 2;
            [yield 2]() {}
        };
    }
    let gen = generate();
    let agen = queue();
    gen.next();
    agen.next();
    syncKey = asyncKey = undefined;
"#;

const RESUME: &str = r#"
    resolveHeritage();
    gen.next('done');
    agen.next('done');
    resolveHeritage = gen = agen = undefined;
"#;

const ABANDONED: &str = r#"
    let escaped;
    try {
        class Lost {
            #earlier() {}
            [(escaped = object => #earlier in object, 'saved')]() {}
            [(() => { throw 9; })()]() {}
            #later() {}
        }
    } catch (error) {
        if (error !== 9) throw error;
    }
"#;

type Rows = BTreeMap<PointKey, Vec<u8>>;

fn inventory(source: &impl InventoryReader) -> Rows {
    let mut rows = BTreeMap::new();
    let mut after = None;
    loop {
        let step = source.next_point(after.as_ref(), read_grant());
        match step.outcome.unwrap() {
            InventoryResult::Point { cursor, value } => {
                assert!(rows.insert(cursor.key().clone(), value).is_none());
                after = Some(cursor);
            }
            InventoryResult::Exhausted => return rows,
            InventoryResult::Deferred => panic!("fixture inventory exceeded its grant"),
        }
    }
}

fn with_prefix<'a>(rows: &'a Rows, prefix: &'a [u8]) -> impl Iterator<Item = (&'a [u8], &'a [u8])> {
    rows.iter().filter_map(move |(key, record)| {
        (key.space == Space::Execution)
            .then(|| key.key.strip_prefix(prefix))
            .flatten()
            .map(|suffix| (suffix, record.as_slice()))
    })
}

fn observed(source: &impl InventoryReader, nodes: &[LocalNode], expected: PathEvidence) {
    const GRANT: Budget = Budget {
        record_operations: 1000,
        logical_bytes: 1 << 30,
    };
    let mut scan = Projection::new(source).unwrap();
    for _ in 0..20_000 {
        let step = scan.advance(GRANT);
        let progress = step.outcome.unwrap();
        assert_ne!(progress, ProjectionProgress::Deferred);
        if progress == ProjectionProgress::Complete {
            for &node in nodes {
                assert_eq!(
                    scan.witness(node, GRANT).outcome.unwrap(),
                    expected,
                    "{node:?}"
                );
            }
            return;
        }
    }
    panic!("fixture projection did not complete");
}

fn registered_symbols(rows: &Rows) -> Vec<LocalNode> {
    rows.iter()
        .flat_map(|(key, value)| local_references(key, value).unwrap().unwrap_or_default())
        .filter_map(|fact| match fact {
            LocalFact::Registration {
                target: target @ LocalNode::DynamicSymbol(_),
                ..
            } => Some(target),
            _ => None,
        })
        .collect()
}

#[test]
fn async_heritage_and_both_generator_builders_retain_their_owned_state_until_resume() {
    let fixture = layout_tests::Fixture::new();
    let memory = MemoryStore::new();
    let path = fixture.database();
    let sqlite = SqliteStore::open_finalization_cells(&path).unwrap();
    let mut a = memory.begin(None).unwrap();
    let mut b = sqlite.begin(None).unwrap();
    seed(&mut a, SUSPENDED, RESUME);
    seed(&mut b, SUSPENDED, RESUME);
    let rows = inventory(&a.finalization_inventory().unwrap());
    assert_eq!(inventory(&b.finalization_inventory().unwrap()), rows);
    let heritage = with_prefix(&rows, DERIVED_HERITAGE_PREFIX).collect::<Vec<_>>();
    assert_eq!(heritage.len(), 1);
    let (address, value) = heritage[0];
    let activation = ClassBuilderOwner::decode(address).unwrap();
    assert_eq!(activation.kind, 0);
    let heritage = SavedHeritage::decode(value).unwrap();
    let heritage_reverse = derived_heritage_owner_key(heritage.scope);
    assert_eq!(rows[&heritage_reverse], activation.encode());

    let mut nodes = vec![LocalNode::Object(heritage.scope)];
    let mut kinds = Vec::new();
    let mut builders = Vec::new();
    for (address, value) in with_prefix(&rows, CLASS_BUILDER_PREFIX) {
        let activation = ClassBuilderOwner::decode(address).unwrap();
        let builder = ClassBuilder::decode(value).unwrap();
        let class =
            ClassConstructor::decode(&rows[&class_constructor_key(builder.constructor)]).unwrap();
        assert_eq!(class.lifecycle, ClassLifecycle::Building);
        assert_eq!(
            rows[&class_builder_owner_key(builder.constructor)],
            activation.encode()
        );
        nodes.extend([builder.constructor, class.prototype, class.scope].map(LocalNode::Object));
        kinds.push(activation.kind);
        builders.push((activation, builder));
    }
    assert_eq!(kinds, [1, 1, 2]);
    assert_eq!(builders[0].0.id, builders[1].0.id);
    assert_ne!(builders[0].0.slot, builders[1].0.slot);
    let symbols = registered_symbols(&rows);
    assert_eq!(symbols.len(), 2);
    nodes.extend(symbols);

    publish(a, "parked-class");
    publish(b, "parked-class");
    drop(sqlite);
    let sqlite = SqliteStore::open_finalization_cells(&path).unwrap();
    {
        let mut a = memory.begin(Some("parked-class")).unwrap();
        let mut b = sqlite.begin(Some("parked-class")).unwrap();
        observed(
            &a.finalization_inventory().unwrap(),
            &nodes,
            PathEvidence::Observed,
        );
        observed(
            &b.finalization_inventory().unwrap(),
            &nodes,
            PathEvidence::Observed,
        );
        run(&mut a, RESUME);
        run(&mut b, RESUME);
        for rows in [
            inventory(&a.finalization_inventory().unwrap()),
            inventory(&b.finalization_inventory().unwrap()),
        ] {
            assert!(with_prefix(&rows, CLASS_BUILDER_PREFIX).next().is_none());
            assert!(with_prefix(&rows, DERIVED_HERITAGE_PREFIX).next().is_none());
            assert!(!rows.contains_key(&heritage_reverse));
            for (_, builder) in &builders {
                assert!(!rows.contains_key(&class_builder_owner_key(builder.constructor)));
                let class =
                    ClassConstructor::decode(&rows[&class_constructor_key(builder.constructor)])
                        .unwrap();
                assert_eq!(class.lifecycle, ClassLifecycle::Complete);
            }
        }
        observed(
            &a.finalization_inventory().unwrap(),
            &nodes,
            PathEvidence::Unproven,
        );
        observed(
            &b.finalization_inventory().unwrap(),
            &nodes,
            PathEvidence::Unproven,
        );
        a.discard().unwrap();
        b.discard().unwrap();
    }

    let a = memory.begin(Some("parked-class")).unwrap();
    let b = sqlite.begin(Some("parked-class")).unwrap();
    observed(
        &a.finalization_inventory().unwrap(),
        &nodes,
        PathEvidence::Observed,
    );
    observed(
        &b.finalization_inventory().unwrap(),
        &nodes,
        PathEvidence::Observed,
    );
    a.discard().unwrap();
    b.discard().unwrap();

    // Cross two existing slots from distinct suspension namespaces, and
    // separately delete the exact reverse heritage companion.
    let crossed = Change::Put(
        class_builder_owner_key(builders[0].1.constructor),
        builders[2].0.encode(),
    );
    let (builder_slot, builder) = builders[1];
    let builder_reverse = class_builder_owner_key(builder.constructor);
    let builder_forward = class_builder_key(builder_slot.kind, builder_slot.id, builder_slot.slot);
    let displaced_slot = ClassBuilderOwner {
        slot: builder_slot.slot + 1,
        ..builder_slot
    };
    let displaced_forward =
        class_builder_key(displaced_slot.kind, displaced_slot.id, displaced_slot.slot);
    for mutations in [
        vec![crossed],
        vec![Change::Delete(heritage_reverse.clone())],
        vec![
            Change::Delete(derived_heritage_key(activation)),
            Change::Delete(heritage_reverse),
        ],
        vec![
            Change::Delete(builder_forward.clone()),
            Change::Delete(builder_reverse.clone()),
        ],
        vec![
            Change::Delete(builder_forward),
            Change::Put(displaced_forward, builder.encode()),
            Change::Put(builder_reverse, displaced_slot.encode()),
        ],
    ] {
        let mut a = memory.begin(Some("parked-class")).unwrap();
        let mut b = sqlite.begin(Some("parked-class")).unwrap();
        a.stage_group(&mutations).unwrap();
        b.stage_group(&mutations).unwrap();
        for error in [
            trace::witnesses(&a.finalization_inventory().unwrap(), directory_grant()).unwrap_err(),
            trace::witnesses(&b.finalization_inventory().unwrap(), directory_grant()).unwrap_err(),
        ] {
            assert_eq!(error.kind, StoreErrorKind::Corrupt, "{error}");
        }
        a.discard().unwrap();
        b.discard().unwrap();
    }
}

#[test]
fn escaped_private_authority_retains_an_abandoned_class_and_its_installed_prefix() {
    const DROP: &str = "if (escaped({})) throw 8; escaped = undefined;";
    let fixture = layout_tests::Fixture::new();
    let memory = MemoryStore::new();
    let sqlite = SqliteStore::open_finalization_cells(fixture.database()).unwrap();
    let mut a = memory.begin(None).unwrap();
    let mut b = sqlite.begin(None).unwrap();
    seed(&mut a, ABANDONED, DROP);
    seed(&mut b, ABANDONED, DROP);
    let rows = inventory(&a.finalization_inventory().unwrap());
    assert_eq!(inventory(&b.finalization_inventory().unwrap()), rows);
    let (scope, authority) = with_prefix(&rows, PRIVATE_CLASS_SCOPE_PREFIX)
        .find_map(|(address, record)| {
            let authority = PrivateClassScope::decode(record).unwrap();
            (authority.abandonment != PrivateClassScope::ACTIVE)
                .then(|| (ObjectId::read(address).unwrap(), authority))
        })
        .expect("computed member failure must leave abandoned private authority");
    let class_key = class_constructor_key(authority.constructor);
    let class = ClassConstructor::decode(&rows[&class_key]).unwrap();
    assert_eq!(class.lifecycle, ClassLifecycle::Abandoned);
    assert_eq!(class.scope, scope);
    let methods: Vec<_> = with_prefix(&rows, PRIVATE_CLASS_METHOD_PREFIX)
        .filter_map(|(address, record)| {
            (decode_private_class_method_key(address).unwrap().0 == scope)
                .then(|| ObjectId::read(record).unwrap())
        })
        .collect();
    assert_eq!(methods.len(), 1, "only the earlier method was installed");
    let nodes = [scope, authority.constructor, class.prototype, methods[0]].map(LocalNode::Object);

    observed(
        &a.finalization_inventory().unwrap(),
        &nodes,
        PathEvidence::Observed,
    );
    observed(
        &b.finalization_inventory().unwrap(),
        &nodes,
        PathEvidence::Observed,
    );
    publish(a, "abandoned-class");
    publish(b, "abandoned-class");
    let mut a = memory.begin(Some("abandoned-class")).unwrap();
    let mut b = sqlite.begin(Some("abandoned-class")).unwrap();
    run(&mut a, DROP);
    run(&mut b, DROP);
    observed(
        &a.finalization_inventory().unwrap(),
        &nodes,
        PathEvidence::Unproven,
    );
    observed(
        &b.finalization_inventory().unwrap(),
        &nodes,
        PathEvidence::Unproven,
    );
    a.discard().unwrap();
    b.discard().unwrap();

    // A locally valid complete lifecycle cannot replace an abandoned one
    // while the recorded private scope and installed prefix stay unchanged.
    let mut false_completion = class;
    false_completion.lifecycle = ClassLifecycle::Complete;
    let mutation = Change::Put(class_key, false_completion.encode());
    let mut a = memory.begin(Some("abandoned-class")).unwrap();
    let mut b = sqlite.begin(Some("abandoned-class")).unwrap();
    a.stage_group(std::slice::from_ref(&mutation)).unwrap();
    b.stage_group(&[mutation]).unwrap();
    for error in [
        trace::witnesses(&a.finalization_inventory().unwrap(), directory_grant()).unwrap_err(),
        trace::witnesses(&b.finalization_inventory().unwrap(), directory_grant()).unwrap_err(),
    ] {
        assert_eq!(error.kind, StoreErrorKind::Corrupt, "{error}");
    }
}
