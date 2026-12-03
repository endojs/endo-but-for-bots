use super::*;
use pigiron::{
    sqlite::{classify_point, PointRole},
    store::StoreErrorKind,
};

pub(super) const SUSPENDED: &str = r#"
    (function (park) {
        const pending = new Promise(function () {});
        const held = { value: 1 };
        const result = park(pending, held);
        const orphan = new Promise(function () {});
        return [pending, held, result, orphan];
    })(async function (pending, held) {
        return held.value + (await pending);
    });
"#;

fn floor_key() -> PointKey {
    PointKey {
        space: Space::Allocation,
        key: b"script-promise".to_vec(),
    }
}

#[test]
fn reopened_suspended_and_orphan_promises_separate_scheduler_and_object_issuance() {
    let scratch = Scratch::new();
    let (reader, [pending, held, reply, orphan]) = checkpoint(&scratch, SUSPENDED, &[]);
    let points = inventory(&reader);
    let floor = floor_key();
    let last_issued = u64::from_be_bytes(points[&floor].as_slice().try_into().unwrap());
    assert_eq!(last_issued, 5);
    assert!(u64::from_be_bytes(orphan.to_bytes()) > last_issued);
    assert_eq!(
        classify_point(OBJECT_METHODS_FORMAT, &floor, &points[&floor]).unwrap(),
        PointRole::PromiseAllocationFloor(last_issued)
    );
    let good = reach(&points);
    assert!(good.unresolved.is_empty(), "{:?}", good.unresolved);
    for id in [pending, held, reply] {
        reached(&good, key(1, id));
    }
    reached(&good, floor.clone());
    unreached(&points, &good, key(1, orphan));

    let mut altered = points.clone();
    altered.insert(floor.clone(), (last_issued - 1).to_be_bytes().to_vec());
    let low = reach(&altered);
    let orphan_gate = PointKey {
        space: Space::Execution,
        key: resolver_gate_key(ResolverGateId(last_issued)).to_vec(),
    };
    assert!(altered.contains_key(&orphan_gate));
    assert!(low.reached.contains(&&floor));
    assert!(low.unresolved.contains(&&floor));
    assert!(low.unresolved.contains(&&orphan_gate));
    assert!(!low.reached.contains(&&orphan_gate));
    reached(&low, key(1, held));
    unreached(&altered, &low, key(1, orphan));

    altered.remove(&floor);
    let missing = reach(&altered);
    assert!(!missing.reached.contains(&&floor));
    assert!(missing.unresolved.contains(&&orphan_gate));
    assert!(missing.unresolved.iter().any(|key| {
        key.space == Space::Execution && key.key.starts_with(b"script-async-value/")
    }));
    assert!(missing
        .unresolved
        .iter()
        .any(|key| { key.space == Space::Root && key.key.starts_with(b"script-async/") }));

    let missing_unresolved: Vec<_> = missing.unresolved.into_iter().cloned().collect();
    altered.insert(floor.clone(), 0_u64.to_be_bytes().to_vec());
    let zero = reach(&altered);
    assert!(zero.reached.contains(&&floor));
    assert!(zero.unresolved.contains(&&floor));
    assert_eq!(
        missing_unresolved,
        zero.unresolved
            .into_iter()
            .filter(|key| **key != floor)
            .cloned()
            .collect::<Vec<_>>()
    );
    altered.insert(floor.clone(), u64::MAX.to_be_bytes().to_vec());
    let exhausted = reach(&altered);
    assert_eq!(exhausted.reached, good.reached);
    assert!(exhausted.unresolved.is_empty());

    altered.insert(floor.clone(), vec![0; 7]);
    assert_eq!(
        classify_point(OBJECT_METHODS_FORMAT, &floor, &altered[&floor])
            .unwrap_err()
            .kind,
        StoreErrorKind::Corrupt
    );
    assert_eq!(
        classify_reachability(
            OBJECT_METHODS_FORMAT,
            altered.iter().map(|(key, body)| (key, body.as_slice()))
        )
        .unwrap_err()
        .kind,
        StoreErrorKind::Corrupt
    );
}

#[test]
fn ordinary_cycle_does_not_require_a_scheduler_allocation_point() {
    let scratch = Scratch::new();
    let (reader, [a, b, live]) = checkpoint(
        &scratch,
        r#"(function () {
            const a = {}, b = {}, live = {};
            a.link = b;
            b.link = a;
            live.link = live;
            return [a, b, live];
        })();"#,
        &[2],
    );
    let mut points = inventory(&reader);
    let floor = floor_key();
    assert!(!points.contains_key(&floor));
    let result = reach(&points);
    assert!(result.unresolved.is_empty());
    for id in [a, b] {
        unreached(&points, &result, key(1, id));
    }
    reached(&result, key(1, live));

    points.insert(floor.clone(), 0_u64.to_be_bytes().to_vec());
    let explicit_zero = reach(&points);
    assert!(explicit_zero.unresolved.is_empty());
    reached(&explicit_zero, floor);
}
