use pigiron::{
    heap::Native,
    sqlite::{classify_point, PointEdge, PointRole},
    store::StoreErrorKind,
};
use pigiron_promise_jobs::{CompartmentId, ValueId};

use super::*;

const SOURCE: &str = "
    function makeCallback() {
        let cleanup = Promise.resolve();
        Object.defineProperty(cleanup, 'then', {value: function (continuation) {
            return continuation;
        }});
        return function () { return cleanup; };
    }
    (function () {
        let yes, no;
        let first = {};
        let second = {};
        let receiver = {then: function (fulfill, reject) { yes = fulfill; no = reject; }};
        let callback = makeCallback();
        Promise.prototype.finally.call(receiver, callback);
        let yesContinuation = yes(first);
        let noContinuation = no(second);
        return [yes, no, yesContinuation, noContinuation, callback, first, second];
    })();
";

fn capture_key(owner: ObjectId) -> PointKey {
    PointKey {
        space: Space::Execution,
        key: [b"script-promise-finally/".as_slice(), &owner.to_bytes()].concat(),
    }
}

fn value_cell(body: &[u8], offset: usize) -> PointKey {
    PointKey {
        space: Space::Execution,
        key: [
            b"script-promise-value/".as_slice(),
            &body[offset..offset + 8],
        ]
        .concat(),
    }
}

#[test]
fn finally_captures_follow_only_their_selected_function() {
    let scratch = Scratch::new();
    let (store, [yes, no, yes_continuation, no_continuation, callback, first, second]) =
        checkpoint(&scratch, SOURCE, &[0, 2]);
    let points = inventory(&store);
    let mut captures = Vec::new();
    for (tag, owner) in [yes, no, yes_continuation, no_continuation]
        .into_iter()
        .enumerate()
    {
        let capture = capture_key(owner);
        let body = &points[&capture];
        assert_eq!(usize::from(body[0]), tag);
        let expected_edges = [9, 17]
            .into_iter()
            .filter_map(|offset| body.get(offset..offset + 8))
            .map(|bytes| {
                PointEdge::PromiseValue(ValueId(u64::from_be_bytes(bytes.try_into().unwrap())))
            });
        let mut edges = vec![PointEdge::Compartment(CompartmentId(1))];
        edges.extend(expected_edges);
        assert_eq!(
            classify_point(OBJECT_METHODS_FORMAT, &capture, body).unwrap(),
            PointRole::PromiseFinallyCapture { owner, edges }
        );
        captures.push(capture);
    }
    let result = reach(&points);
    for (point, expected) in [
        (captures[0].clone(), true),
        (captures[1].clone(), false),
        (captures[2].clone(), true),
        (captures[3].clone(), false),
        (key(1, callback), true),
        (key(1, first), true),
        (key(1, second), false),
    ] {
        assert_eq!(result.reached.contains(&&point), expected, "{point:?}");
        assert!(!result.unresolved.contains(&&point), "{point:?}");
    }

    for (capture, selected) in captures.iter().zip([true, false, true, false]) {
        let body = &points[capture];
        let cells = (9..body.len()).step_by(8);
        for offset in cells {
            let cell = value_cell(body, offset);
            // The two wrappers can share their callback and constructor cells.
            if selected || !matches!(body[0], 1) {
                assert_eq!(result.reached.contains(&&cell), selected, "{cell:?}");
            }
            assert!(!result.unresolved.contains(&&cell), "{cell:?}");
        }
    }

    for capture in &captures[2..] {
        let mut broken = points.clone();
        broken.remove(&value_cell(&points[capture], 9)).unwrap();
        let result = reach(&broken);
        assert!(result.unresolved.contains(&capture));
        assert!(!result.reached.contains(&capture));
    }

    for (point, replacement) in [
        (key(1, yes), Some(vec![1])),
        (key(1, yes), None),
        (captures[0].clone(), None),
        (
            captures[0].clone(),
            Some({
                let mut body = points[&captures[0]].clone();
                body[1..9].copy_from_slice(&u64::MAX.to_be_bytes());
                body
            }),
        ),
        (
            value_cell(&points[&captures[0]], 9),
            Some(encode_value(&Value::Null)),
        ),
        (
            value_cell(&points[&captures[0]], 17),
            Some(encode_value(&Value::Native(Native::PromiseThen))),
        ),
    ] {
        let mut broken = points.clone();
        if let Some(body) = replacement {
            broken.insert(point, body);
        } else {
            broken.remove(&point);
        }
        let result = reach(&broken);
        let capture = &captures[0];
        assert!(!result.reached.contains(&capture));
        assert!(!result.reached.contains(&&key(1, callback)));
        if broken.contains_key(capture) {
            assert!(result.unresolved.contains(&capture));
        }
        if broken.get(&key(1, yes)) == points.get(&key(1, yes)) {
            assert!(result.unresolved.contains(&&key(1, yes)));
        }
    }

    let capture = &captures[2];
    let body = &points[capture];
    let mut invalid_tag = body.clone();
    invalid_tag[0] = 4;
    let mut zero_id = body.clone();
    zero_id[9..17].fill(0);
    for bad in [&body[..16], &invalid_tag, &zero_id] {
        assert_eq!(
            classify_point(OBJECT_METHODS_FORMAT, capture, bad)
                .unwrap_err()
                .kind,
            StoreErrorKind::Corrupt
        );
    }
    assert_eq!(
        classify_point("15", capture, body).unwrap_err().kind,
        StoreErrorKind::UnsupportedFormat
    );
}
