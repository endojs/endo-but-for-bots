use super::*;
use crate::{
    heap::{encode_value, Value},
    store::StoreErrorKind,
};
use std::collections::BTreeMap;

const ORDINAL: NonZeroU64 = NonZeroU64::MAX;
const PRIOR: NonZeroU64 = NonZeroU64::MIN;
const CURRENT: NonZeroU64 = NonZeroU64::MAX;
const HELD: usize = 131_073;

fn object(id: u64) -> ObjectId {
    ObjectId::from_bytes(id.to_be_bytes())
}

fn suffix(id: u64) -> Vec<u8> {
    encode_value(&Value::Object(object(id)))
}

fn apply(records: &mut BTreeMap<PointKey, Vec<u8>>, changes: Vec<Change>) {
    let mut touched = std::collections::BTreeSet::new();
    for change in changes {
        match change {
            Change::Put(key, body) => {
                assert!(touched.insert(key.clone()), "{key:?}");
                records.insert(key, body);
            }
            Change::Delete(key) => {
                assert!(touched.insert(key.clone()), "{key:?}");
                assert!(records.remove(&key).is_some(), "{key:?}");
            }
        }
    }
}

#[test]
fn active_transitions_keep_exact_held_and_token_companions() {
    let owner = object(1);
    let target = suffix(2);
    let distinct_token = suffix(3);
    let frame_key = cell_key(owner, ORDINAL);
    let held = held_key(owner, ORDINAL);
    let clearing = locator(owner, ORDINAL, CURRENT).unwrap();
    let (vat, vat_body) = vat_record(clearing);
    let (by_owner, owner_body) = owner_record(clearing);

    for token in [
        None,
        Some(target.as_slice()),
        Some(distinct_token.as_slice()),
    ] {
        for owner_live in [false, true] {
            for target_live in [false, true] {
                for independent_token_live in [false, true] {
                    let frame = CellFrame::encode(&target, token, HELD).unwrap();
                    let mut rows = BTreeMap::from([
                        (frame_key.clone(), frame.clone()),
                        (held.clone(), vec![42; HELD]),
                    ]);
                    let token_key =
                        token.map(|token| super::token_key(owner, ORDINAL, token).unwrap());
                    if let Some(key) = &token_key {
                        rows.insert(key.clone(), vec![1]);
                    }
                    let mut queries = Vec::new();
                    let changes = active(
                        owner,
                        ORDINAL,
                        &frame,
                        CURRENT,
                        |key| {
                            queries.push(key.to_vec());
                            if key == target {
                                Ok(target_live)
                            } else {
                                assert_eq!(key, distinct_token);
                                Ok(independent_token_live)
                            }
                        },
                        owner_live,
                    )
                    .unwrap();
                    let token_expires = token.is_some_and(|token| {
                        if token == target {
                            !target_live
                        } else {
                            !independent_token_live
                        }
                    });
                    let edits = if !owner_live {
                        2 + usize::from(token.is_some())
                    } else if target_live {
                        2 * usize::from(token_expires)
                    } else {
                        3 + usize::from(token_expires)
                    };
                    assert_eq!(changes.len(), edits);
                    apply(&mut rows, changes);
                    if !owner_live {
                        assert!(queries.is_empty());
                        assert!(rows.is_empty());
                        continue;
                    }
                    assert_eq!(queries.first(), Some(&target));
                    assert_eq!(
                        queries.len(),
                        if token == Some(distinct_token.as_slice()) {
                            2
                        } else {
                            1
                        }
                    );
                    assert_eq!(rows.get(&held), Some(&vec![42; HELD]));
                    let kept = token.filter(|token| {
                        if *token == target {
                            target_live
                        } else {
                            independent_token_live
                        }
                    });
                    if let Some(token_key) = token_key {
                        assert_eq!(rows.contains_key(&token_key), kept.is_some());
                    }
                    if target_live {
                        let next = CellFrame::decode(&rows[&frame_key]).unwrap();
                        assert_eq!(next.target, target);
                        assert_eq!(next.token, kept);
                        assert_eq!(next.held_width, HELD);
                        assert!(!rows.contains_key(&vat));
                        assert!(!rows.contains_key(&by_owner));
                    } else {
                        let next = ClearedFrame::decode(&rows[&frame_key]).unwrap();
                        assert_eq!(
                            next,
                            ClearedFrame {
                                collection: CURRENT,
                                token: kept,
                                held_width: HELD
                            }
                        );
                        assert_eq!(rows.get(&vat), Some(&vat_body));
                        assert_eq!(rows.get(&by_owner), Some(&owner_body));
                    }
                }
            }
        }
    }
}

#[test]
fn cleared_token_expiry_preserves_prior_order_and_retirement_removes_both_indexes() {
    let owner = object(1);
    let spelling = suffix(3);
    let frame_key = cell_key(owner, ORDINAL);
    let held = held_key(owner, ORDINAL);
    let prior = locator(owner, ORDINAL, PRIOR).unwrap();
    let (vat, vat_body) = vat_record(prior);
    let (by_owner, owner_body) = owner_record(prior);
    let token_key = super::token_key(owner, ORDINAL, &spelling).unwrap();
    for token in [None, Some(spelling.as_slice())] {
        for owner_live in [false, true] {
            for token_live in [false, true] {
                let frame = ClearedFrame {
                    collection: PRIOR,
                    token,
                    held_width: 1,
                }
                .encode()
                .unwrap();
                let mut rows = BTreeMap::from([
                    (frame_key.clone(), frame.clone()),
                    (held.clone(), vec![0]),
                    (vat.clone(), vat_body.clone()),
                    (by_owner.clone(), owner_body.clone()),
                ]);
                if token.is_some() {
                    rows.insert(token_key.clone(), vec![1]);
                }
                let mut queries = 0;
                let changes = cleared(
                    owner,
                    ORDINAL,
                    &frame,
                    CURRENT,
                    |key| {
                        queries += 1;
                        assert_eq!(key, spelling);
                        Ok(token_live)
                    },
                    owner_live,
                )
                .unwrap();
                assert_eq!(queries, usize::from(owner_live && token.is_some()));
                assert_eq!(
                    changes.len(),
                    if owner_live {
                        2 * usize::from(token.is_some() && !token_live)
                    } else {
                        4 + usize::from(token.is_some())
                    }
                );
                apply(&mut rows, changes);
                if owner_live {
                    let expected_token = token.filter(|_| token_live);
                    assert_eq!(rows.get(&held), Some(&vec![0]));
                    assert_eq!(rows.get(&vat), Some(&vat_body));
                    assert_eq!(rows.get(&by_owner), Some(&owner_body));
                    assert_eq!(rows.contains_key(&token_key), expected_token.is_some());
                    assert_eq!(
                        ClearedFrame::decode(&rows[&frame_key]).unwrap(),
                        ClearedFrame {
                            collection: PRIOR,
                            token: expected_token,
                            held_width: 1,
                        }
                    );
                } else {
                    assert!(rows.is_empty());
                }
            }
        }
    }
}

#[test]
fn invalid_frames_fail_even_for_dead_owners_and_before_any_mark_query() {
    let owner = object(1);
    let valid = suffix(2);
    let invalid = suffix(0);
    let not_weak = [0, 0, 0];
    let active_body = CellFrame::encode(&valid, Some(&valid), 1).unwrap();
    let cleared_body = ClearedFrame {
        collection: PRIOR,
        token: Some(&valid),
        held_width: 1,
    }
    .encode()
    .unwrap();

    for owner_live in [false, true] {
        for body in [
            CellFrame::encode(&valid, Some(&invalid), 1).unwrap(),
            CellFrame::encode(&not_weak, Some(&valid), 1).unwrap(),
            active_body[..active_body.len() - 1].to_vec(),
            cleared_body.clone(),
        ] {
            let err = active(
                owner,
                ORDINAL,
                &body,
                CURRENT,
                |_| panic!("invalid active frame queried"),
                owner_live,
            )
            .unwrap_err();
            assert_eq!(err.kind, StoreErrorKind::Corrupt);
        }
        let mut invalid_token = cleared_body.clone();
        invalid_token[10..10 + invalid.len()].copy_from_slice(&invalid);
        for (body, collection) in [
            (invalid_token.as_slice(), CURRENT),
            (&cleared_body[..cleared_body.len() - 1], CURRENT),
            (cleared_body.as_slice(), PRIOR),
            (active_body.as_slice(), CURRENT),
        ] {
            let err = cleared(
                owner,
                ORDINAL,
                body,
                collection,
                |_| panic!("invalid cleared frame queried"),
                owner_live,
            )
            .unwrap_err();
            assert_eq!(err.kind, StoreErrorKind::Corrupt);
        }
        let future = ClearedFrame {
            collection: CURRENT,
            token: None,
            held_width: 1,
        }
        .encode()
        .unwrap();
        assert_eq!(
            cleared(
                owner,
                ORDINAL,
                &future,
                PRIOR,
                |_| panic!("future frame queried"),
                owner_live
            )
            .unwrap_err()
            .kind,
            StoreErrorKind::Corrupt
        );
    }
    assert_eq!(
        active(
            object(0),
            ORDINAL,
            &active_body,
            CURRENT,
            |_| panic!(),
            false
        )
        .unwrap_err()
        .kind,
        StoreErrorKind::Corrupt
    );
    assert_eq!(
        cleared(
            object(0),
            ORDINAL,
            &cleared_body,
            CURRENT,
            |_| panic!(),
            false
        )
        .unwrap_err()
        .kind,
        StoreErrorKind::Corrupt
    );
}

#[test]
fn mark_source_errors_are_propagated_without_yielding_partial_edits() {
    let owner = object(1);
    let target = suffix(2);
    let token = suffix(3);
    let body = CellFrame::encode(&target, Some(&token), 1).unwrap();
    let source_error = crate::store::problem(StoreErrorKind::Storage, "liveness read failed");
    assert_eq!(
        active(
            owner,
            ORDINAL,
            &body,
            CURRENT,
            |key| {
                if key == target {
                    Ok(false)
                } else {
                    Err(source_error.clone())
                }
            },
            true
        )
        .unwrap_err(),
        source_error
    );
    let body = ClearedFrame {
        collection: PRIOR,
        token: Some(&token),
        held_width: 1,
    }
    .encode()
    .unwrap();
    assert_eq!(
        cleared(
            owner,
            ORDINAL,
            &body,
            CURRENT,
            |_| Err(source_error.clone()),
            true
        )
        .unwrap_err(),
        source_error
    );
}
