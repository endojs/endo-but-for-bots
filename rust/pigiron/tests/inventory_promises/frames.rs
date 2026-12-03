use super::{
    bind, checkpoint, guest, inventory, reach, reached, PointKey, Points, Scratch, Space, Value,
    REVISION,
};

const FRAME: &[u8] = b"script-async-frame/";
const SETUP: &str = r#"
    'use strict';
    (function () {
        let release;
        const gate = new Promise(resolve => { release = resolve; });
        async function loops() {
            for (const field in {a: 1, b: 2}) {
                for (const item of [23, 24]) {
                    try { return {answer: item, field: field}; }
                    finally { await gate; }
                }
            }
        }
        async function pattern() {
            const [first = await gate, next] = [undefined, 5];
            return first + next;
        }
        async function builders() {
            function sum(x, y) { return x + y; }
            const obj = { ...{start: 7}, result: sum(...[11], await gate) };
            return obj.start + obj.result;
        }
        return [release, loops(), pattern(), builders(), { surplusWitness: 1 }];
    })();
"#;

fn family<'a>(points: &'a Points, prefix: &[u8]) -> Vec<&'a PointKey> {
    points
        .keys()
        .filter(|p| p.space == Space::Execution && p.key.starts_with(prefix))
        .collect()
}

fn owner_header<'a>(points: &'a Points, slot: &PointKey, prefix: &[u8]) -> &'a PointKey {
    let id = &slot.key[prefix.len()..prefix.len() + 8];
    family(points, FRAME)
        .into_iter()
        .find(|p| &p.key[FRAME.len()..] == id)
        .unwrap()
}

#[test]
fn reopened_frames_retain_pending_returns_patterns_cursors_and_builders() {
    let scratch = Scratch::new();
    let (store, [release, loops, pattern, builders, _]) = checkpoint(&scratch, SETUP, &[]);
    let points = inventory(&store);
    let mut resumed = store.begin(Some(REVISION)).unwrap();
    for (name, object) in [
        ("release", release),
        ("loops", loops),
        ("pattern", pattern),
        ("builders", builders),
    ] {
        bind(&mut resumed, name, object);
    }
    guest(
        &mut resumed,
        r#"
        loops.then(v => { globalThis.loopOk = v.answer === 23 && v.field === 'a'; });
        pattern.then(v => { globalThis.patternValue = v; });
        builders.then(v => { globalThis.builtValue = v; });
        release(13);
    "#,
    );
    assert_eq!(
        guest(
            &mut resumed,
            "loopOk && patternValue === 18 && builtValue === 31;"
        ),
        Value::Bool(true)
    );
    resumed.discard().unwrap();

    let result = reach(&points);
    assert_eq!(family(&points, FRAME).len(), 3);
    for prefix in [
        FRAME,
        b"script-async-pending/",
        b"script-async-for-in/",
        b"script-async-for-of/",
        b"script-async-binding-iterator/",
        b"script-async-binding-reference/",
        b"script-async-spread/",
        b"script-async-object-literal/",
        b"script-object-literal-owner/",
        b"script-spread-builder/",
        b"script-spread-entry/",
        b"script-spread-receiver/",
        b"script-spread-callee/",
        b"script-for-in-cursor/",
        b"script-for-in-snapshot/",
        b"script-for-in-seen/",
        b"script-for-in-visit/",
    ] {
        let rows = family(&points, prefix);
        assert!(
            !rows.is_empty(),
            "guest did not exercise {}",
            String::from_utf8_lossy(prefix)
        );
        for row in rows {
            reached(&result, row.clone());
        }
    }
}

#[test]
fn frame_validation_detects_missing_extra_and_mismatched_persisted_state() {
    let scratch = Scratch::new();
    let (store, _): (_, [_; 5]) = checkpoint(&scratch, SETUP, &[]);
    let points = inventory(&store);
    let headers = family(&points, FRAME);
    let valid = reach(&points);
    for header in &headers {
        reached(&valid, (*header).clone());
    }
    for prefix in [
        b"script-async-scope/".as_slice(),
        b"script-async-value/",
        b"script-async-pending/",
        b"script-async-for-in/",
        b"script-async-for-of/",
        b"script-async-binding-iterator/",
        b"script-async-binding-reference/",
        b"script-async-spread/",
        b"script-async-object-literal/",
    ] {
        let slot = family(&points, prefix)[0];
        let owner = owner_header(&points, slot, prefix);
        let mut missing = points.clone();
        missing.remove(slot).unwrap();
        let result = reach(&missing);
        assert!(result.unresolved.contains(&owner), "missing {slot:?}");
        for &other in &headers {
            if other != owner {
                reached(&result, other.clone());
            }
        }

        let mut surplus = points.clone();
        let mut extra = slot.clone();
        let end = extra.key.len();
        extra.key[end - 4..].copy_from_slice(&64_u32.to_be_bytes());
        assert!(surplus
            .insert(extra.clone(), points[slot].clone())
            .is_none());
        let result = reach(&surplus);
        assert!(result.unresolved.contains(&&extra), "surplus {extra:?}");
        assert!(!result.reached.contains(&&extra));
        assert!(
            result.unresolved.contains(&owner),
            "extra slot did not invalidate {owner:?}"
        );
    }

    let header = headers[0];
    for (start, invalid) in [(32, u32::MAX), (36, 0)] {
        let mut wrong = points.clone();
        wrong.get_mut(header).unwrap()[start..start + 4].copy_from_slice(&invalid.to_be_bytes());
        let result = reach(&wrong);
        assert!(
            result.unresolved.contains(&header),
            "header field at {start}"
        );
        for &other in &headers[1..] {
            reached(&result, other.clone());
        }
    }
}

#[test]
fn overstated_frame_counts_cannot_retain_an_unrelated_object() {
    let scratch = Scratch::new();
    let (store, [_, _, _, _, witness]) = checkpoint(&scratch, SETUP, &[]);
    let points = inventory(&store);
    let pattern = b"script-async-binding-iterator/";
    let header = owner_header(&points, family(&points, pattern)[0], pattern);
    let owner = &header.key[FRAME.len()..];
    let field = |offset| u32::from_be_bytes(points[header][offset..offset + 4].try_into().unwrap());
    let scope_count = field(89);
    let operand_count = field(93);
    let saved_count = field(97);
    let object = super::key(1, witness);
    super::unreached(&points, &reach(&points), object.clone());

    for (prefix, index, offset, count, payload) in [
        (
            b"script-async-scope/".as_slice(),
            scope_count,
            89,
            scope_count,
            [&[1][..], &witness.to_bytes()].concat(),
        ),
        (
            b"script-async-value/",
            2 + operand_count + saved_count,
            97,
            saved_count,
            [&[1][..], &super::encode_value(&Value::Object(witness))].concat(),
        ),
    ] {
        let mut changed = points.clone();
        changed.get_mut(header).unwrap()[offset..offset + 4]
            .copy_from_slice(&(count + 1).to_be_bytes());
        let extra = super::execution([prefix, owner, &index.to_be_bytes()].concat());
        assert!(changed.insert(extra.clone(), payload).is_none());
        let result = reach(&changed);
        assert!(result.unresolved.contains(&header));
        assert!(result.unresolved.contains(&&extra));
        assert!(!result.reached.contains(&&extra));
        super::unreached(&changed, &result, object.clone());
    }
}

#[test]
fn an_incomplete_cursor_preserves_independently_owned_names() {
    let scratch = Scratch::new();
    let (store, _): (_, [_; 5]) = checkpoint(&scratch, SETUP, &[]);
    let points = inventory(&store);
    let slot_prefix = b"script-async-for-in/";
    let slot = family(&points, slot_prefix)[0];
    let owner = owner_header(&points, slot, slot_prefix);
    let cursor = family(&points, b"script-for-in-cursor/")[0];
    let snapshots = family(&points, b"script-for-in-snapshot/");
    assert_eq!(snapshots.len(), 2);
    let seen = family(&points, b"script-for-in-seen/")[0];
    let visit = family(&points, b"script-for-in-visit/")[0];
    for absent in [seen, snapshots[0]] {
        let mut changed = points.clone();
        changed.remove(absent).unwrap();
        let result = reach(&changed);
        assert!(result.unresolved.contains(&owner));
        for point in [cursor, slot] {
            assert!(result.reached.contains(&point), "{point:?}");
            assert!(result.unresolved.contains(&point), "{point:?}");
        }
        reached(&result, snapshots[1].clone());
        if absent == seen {
            assert!(result.unresolved.contains(&visit));
            assert!(!result.reached.contains(&visit));
        } else {
            reached(&result, seen.clone());
            reached(&result, visit.clone());
        }
    }
}
