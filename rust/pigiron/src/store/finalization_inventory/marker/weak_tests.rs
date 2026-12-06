use super::*;

fn object(raw: u64) -> ObjectId {
    ObjectId::from_bytes(raw.to_be_bytes())
}

fn builders() -> Vec<GraphBuilder> {
    let snapshot = SnapshotId([9; 32]);
    #[cfg(feature = "native-sqlite")]
    return vec![
        GraphBuilder::new(snapshot),
        GraphBuilder::sqlite(snapshot).unwrap(),
    ];
    #[cfg(not(feature = "native-sqlite"))]
    vec![GraphBuilder::new(snapshot)]
}

#[test]
fn weak_locator_bytes_preserve_role_owner_and_cell_order() {
    let owner = object(u64::MAX);
    let later = NonZeroU64::new(256).unwrap();
    let sooner = NonZeroU64::new(255).unwrap();
    let cases = [
        WeakLocator::Map(owner),
        WeakLocator::Set(object(1)),
        WeakLocator::Target(object(1), sooner),
        WeakLocator::Target(object(1), later),
        WeakLocator::Token(object(1), NonZeroU64::MAX),
    ];
    for (role, locator) in [0, 1, 2, 2, 3].into_iter().zip(cases) {
        let raw = locator.encode();
        assert_eq!(raw[0], role);
        assert_eq!(WeakLocator::decode(raw).unwrap(), locator);
    }
    assert!(cases
        .map(WeakLocator::encode)
        .windows(2)
        .all(|pair| pair[0] < pair[1]));
    let valid = WeakLocator::Target(owner, sooner).encode();
    for damaged in [
        [4; 17],
        WeakLocator::Map(object(0)).encode(),
        [&[2][..], &valid[1..9], &[0; 8]]
            .concat()
            .try_into()
            .unwrap(),
        [&[0][..], &valid[1..]].concat().try_into().unwrap(),
    ] {
        assert_eq!(
            WeakLocator::decode(damaged).unwrap_err().kind,
            StoreErrorKind::Corrupt
        );
    }
}

#[test]
fn weak_ranges_are_strict_typed_and_do_not_add_mark_edges() {
    let target = LocalNode::DynamicSymbol(DynamicSymbolId::new(1).unwrap());
    let same_bytes = LocalNode::Object(object(1));
    let owner = object(2);
    let cell = NonZeroU64::MAX;
    let expected = [
        WeakLocator::Map(owner),
        WeakLocator::Set(owner),
        WeakLocator::Target(owner, cell),
        WeakLocator::Token(owner, cell),
    ];
    for mut builder in builders() {
        for node in [target, same_bytes, LocalNode::Object(owner)] {
            builder.add_node(node).unwrap();
        }
        builder.add_root(LocalNode::Object(owner)).unwrap();
        for locator in expected.iter().rev() {
            builder.add_weak_locator(target, *locator).unwrap();
        }
        builder
            .add_weak_locator(same_bytes, WeakLocator::Token(owner, cell))
            .unwrap();
        let frozen = builder.freeze().unwrap();
        assert_eq!(frozen.next_node(None), Some(same_bytes));
        assert_eq!(
            frozen.next_node(Some(LocalNode::Object(owner))),
            Some(target)
        );
        assert_eq!(frozen.next_node(Some(target)), None);
        let mut after = None;
        for locator in expected {
            assert_eq!(
                frozen.next_weak_locator(target, after).unwrap(),
                Some(locator)
            );
            after = Some(locator);
        }
        assert_eq!(frozen.next_weak_locator(target, after).unwrap(), None);
        assert_eq!(
            frozen.next_weak_locator(same_bytes, None).unwrap(),
            Some(WeakLocator::Token(owner, cell))
        );
        assert_eq!(
            frozen
                .next_weak_locator(target, Some(WeakLocator::Map(object(99))))
                .err()
                .unwrap()
                .kind,
            StoreErrorKind::Corrupt
        );
        let mut mark = frozen.start();
        loop {
            if mark
                .step(crate::store::ephemeron::ADVANCING_BUDGET)
                .progress
                .unwrap()
                == crate::store::ephemeron::Progress::Complete
            {
                break;
            }
        }
        for node in [target, same_bytes] {
            assert_eq!(
                mark.probe(node, crate::store::ephemeron::ADVANCING_BUDGET)
                    .outcome,
                Probe::Unmarked
            );
        }
    }
}

#[test]
fn duplicate_or_uninterned_weak_facts_poison_the_graph() {
    let target = LocalNode::Object(object(1));
    let owner = LocalNode::Object(object(2));
    let locator = WeakLocator::Map(object(2));
    for missing in [
        None,
        Some(target),
        Some(owner),
        Some(LocalNode::Compartment(1)),
    ] {
        for mut builder in builders() {
            for node in [target, owner, LocalNode::Compartment(1)] {
                if missing != Some(node) || matches!(node, LocalNode::Compartment(_)) {
                    builder.add_node(node).unwrap();
                }
            }
            let attached = if let Some(compartment @ LocalNode::Compartment(_)) = missing {
                compartment
            } else {
                target
            };
            if missing.is_none() {
                builder.add_weak_locator(attached, locator).unwrap();
            }
            let error = builder.add_weak_locator(attached, locator).unwrap_err();
            assert_eq!(error.kind, StoreErrorKind::Corrupt);
            assert_eq!(builder.freeze().err(), Some(error));
        }
    }
}

#[test]
fn weak_seek_resumes_at_high_fanout_and_stays_in_its_target_range() {
    let first = LocalNode::Object(object(1));
    let second = LocalNode::Object(object(2));
    let owner = object(3);
    for mut builder in builders() {
        for node in [first, second, LocalNode::Object(owner)] {
            builder.add_node(node).unwrap();
        }
        for cell in 1..=1024 {
            builder
                .add_weak_locator(
                    first,
                    WeakLocator::Target(owner, NonZeroU64::new(cell).unwrap()),
                )
                .unwrap();
        }
        builder
            .add_weak_locator(second, WeakLocator::Map(owner))
            .unwrap();
        let graph = builder.freeze().unwrap();
        let locator = |cell| WeakLocator::Target(owner, NonZeroU64::new(cell).unwrap());
        assert_eq!(
            graph.next_weak_locator(first, Some(locator(1023))).unwrap(),
            Some(locator(1024))
        );
        assert_eq!(
            graph.next_weak_locator(first, Some(locator(1024))).unwrap(),
            None
        );
        assert_eq!(
            graph.next_weak_locator(second, None).unwrap(),
            Some(WeakLocator::Map(owner))
        );
    }
}

#[test]
fn logical_projection_pays_per_fact_before_interning_or_installing() {
    for mut builder in builders() {
        let fuel = Fuel::new(4);
        builder.set_fuel(fuel.clone());
        let owner = object(1);
        let owner_node = LocalNode::Object(owner);
        let key = LocalNode::Object(object(2));
        let value = LocalNode::Object(object(3));
        builder.add_node(owner_node).unwrap();
        builder.add_root(owner_node).unwrap();
        builder.add_ephemeron(owner_node, key, value).unwrap();
        builder
            .add_weak_locator(key, WeakLocator::Map(owner))
            .unwrap();
        assert_eq!(fuel.remaining(), 0);
        assert!(!fuel.exhausted());

        let extra = LocalNode::Object(object(4));
        let error = builder.add_strong(value, extra).unwrap_err();
        assert!(fuel.exhausted());
        assert_eq!(fuel.remaining(), 0);
        assert!(!builder.names.identifiers.contains_key(&extra));
        assert!(matches!(builder.freeze(), Err(rejected) if rejected == error));
    }
}
