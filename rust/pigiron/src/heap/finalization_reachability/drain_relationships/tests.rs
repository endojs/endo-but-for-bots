use crate::{
    heap::{
        async_generators::HANDLER_TAG, encode_value,
        finalization_reachability::async_from_sync::joined as dispatcher, Value,
    },
    program_wire::{compile_artifact_for_profile, install_for_profile},
    store::{
        finalization_inventory::{Budget, FinalizationInventorySource, InventoryResult},
        MemoryStore, Store, StoreErrorKind,
    },
    vm::{create_finalization_cells_compartment, run_delivery, DeliveryProgress},
};

use super::*;

type Rows = Vec<(PointKey, Vec<u8>)>;

fn guest_rows() -> Rows {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_finalization_cells_compartment(&mut group, 0, &[]).unwrap();
    let script = r#"
        const waiting = new Promise(() => {});
        async function* empty() {}
        const drain = empty();
        drain.return(waiting);
        drain.next(12);
        drain.throw(24);
        const complete = empty();
        complete.next();
        const parked = empty();
    "#;
    let artifact = compile_artifact_for_profile(script, PROFILE).unwrap();
    install_for_profile(&mut group, 0, &artifact, PROFILE).unwrap();
    let outcome = run_delivery(&mut group, 0, script, 200_000).unwrap();
    assert!(
        matches!(outcome, DeliveryProgress::Quiescent { .. }),
        "{outcome:?}"
    );

    let inventory = group.finalization_inventory().unwrap();
    let allowance = Budget {
        record_operations: 32,
        logical_bytes: 1_048_640,
    };
    let mut after = None;
    let mut rows = Vec::new();
    loop {
        match inventory
            .next_point(after.as_ref(), allowance)
            .outcome
            .unwrap()
        {
            InventoryResult::Point { cursor, value } => {
                rows.push((cursor.key().clone(), value));
                after = Some(cursor);
            }
            InventoryResult::Exhausted => return rows,
            InventoryResult::Deferred => panic!("guest fixture must fit allowance"),
        }
    }
}

type Claim = (u64, u64, InternalHandler, InternalHandler);

fn attested_claims(rows: &Rows) -> (promise_relationships::Image, Vec<Claim>) {
    let mut image = promise_relationships::Image::default();
    let mut routes = dispatcher::Image::default();
    for (key, record) in rows {
        routes.observe(key, record).unwrap();
        if key.space == Space::Heap && key.key.starts_with(&[1]) && record == &[HANDLER_TAG] {
            continue;
        }
        image.observe(key, record).unwrap();
    }
    let mut cursor = None;
    while let Some(key) = image.next_key(cursor) {
        if let promise_relationships::Joined::NeedsInternalHandlers {
            promise,
            index,
            fulfilled,
            rejected,
        } = image.verify(key).unwrap()
        {
            routes
                .accept_internal_handlers(promise, index, fulfilled, rejected)
                .unwrap();
        }
        cursor = Some(key);
    }
    let mut cursor = None;
    let mut claims = Vec::new();
    while let Some(key) = routes.next_key(cursor) {
        if let dispatcher::Joined::NeedsAsyncGeneratorDrain {
            promise,
            index,
            fulfilled,
            rejected,
        } = routes.verify(key, &image).unwrap()
        {
            claims.push((promise, index, fulfilled, rejected));
        }
        cursor = Some(key);
    }
    (image, claims)
}

fn accept(image: &mut Image, claims: &[Claim]) {
    for &(promise, index, fulfilled, rejected) in claims {
        image
            .accept_drain(promise, index, fulfilled, rejected)
            .unwrap();
    }
}

fn build(rows: &Rows) -> Image {
    let mut image = Image::default();
    for (key, record) in rows {
        image.observe(key, record).unwrap();
    }
    image
}

fn token(rows: &Rows) -> (u64, ObjectId, u64) {
    rows.iter()
        .find_map(
            |(key, record)| match combinators::decode_point(key, record).unwrap() {
                Some(combinators::Role::Drain {
                    token,
                    generator,
                    head,
                    ..
                }) => Some((token, generator, head)),
                _ => None,
            },
        )
        .unwrap()
}

fn expect_corrupt(result: Result<Joined, StoreError>) {
    assert_eq!(result.unwrap_err().kind, StoreErrorKind::Corrupt);
}

#[test]
fn guest_pending_drain_joins_checked_pair_and_fifo_in_both_directions() {
    let rows = guest_rows();
    let (promises, claims) = attested_claims(&rows);
    let [(promise, index, fulfilled, rejected)] = claims.as_slice() else {
        panic!("expected exactly one guest drain reaction");
    };
    let (token, owner, head) = token(&rows);

    let mut image = build(&rows);
    expect_corrupt(image.verify(Key::Drain(token), &promises));
    accept(&mut image, &claims);
    let mut cursor = None;
    let mut verified_generators = Vec::new();
    let mut requests = Vec::new();
    let mut activations = 0;
    let mut drain_count = 0;
    while let Some(key) = image.next_key(cursor) {
        assert!(cursor.is_none_or(|prior| prior < key));
        match image.verify(key, &promises).unwrap() {
            Joined::NoEdges => {}
            Joined::Generator { generator, home } => {
                assert_eq!(home, 0);
                verified_generators.push(generator);
            }
            Joined::NeedsActivation { .. } => activations += 1,
            Joined::Drain {
                token: id,
                generator,
                head: ordinal,
                home,
                promise: source,
                index: position,
                fulfilled: yes,
                rejected: no,
            } => {
                assert_eq!(
                    (id, generator, ordinal, home, source, position, yes, no),
                    (
                        token,
                        owner,
                        head,
                        0,
                        *promise,
                        *index,
                        fulfilled.owner,
                        rejected.owner
                    )
                );
                drain_count += 1;
            }
            Joined::Request {
                generator,
                ordinal,
                kind,
                capability,
                value,
            } => {
                assert_eq!(generator, owner);
                assert_ne!(capability, 0);
                requests.push((ordinal, kind, value));
            }
        }
        cursor = Some(key);
    }
    assert!(verified_generators.contains(&owner));
    assert_eq!(verified_generators.len(), 2);
    assert_eq!((activations, drain_count), (1, 1));
    let source = ObjectId::from_bytes(promise.to_be_bytes());
    assert_eq!(
        requests,
        [
            (head, Kind::Return, Some(Identity::Object(source))),
            (head + 1, Kind::Normal, None),
            (head + 2, Kind::Throw, None),
        ]
    );
}

#[test]
fn malformed_reverse_links_and_head_request_fail_independently() {
    let rows = guest_rows();
    let (promises, claims) = attested_claims(&rows);
    let (token, generator, head) = token(&rows);
    let handler = claims[0].2.owner;
    let handler_key = crate::heap::async_generators::key(
        b"-handler/",
        u64::from_be_bytes(handler.to_bytes()),
        &[],
    );
    let request_key = crate::heap::async_generators::key(
        b"-request/",
        u64::from_be_bytes(generator.to_bytes()),
        &head.to_be_bytes(),
    );
    let (_, request_bytes) = rows.iter().find(|(key, _)| *key == request_key).unwrap();
    let capability = nonzero_word(&request_bytes[1..9]).unwrap();
    let request_reverse = crate::heap::async_generators::key(b"-capability/", capability, &[]);
    let mut wrong_handler = Image::default();
    let mut missing_reverse = Image::default();
    let mut wrong_head = Image::default();
    for (key, record) in &rows {
        if *key == handler_key {
            let mut swapped = record.clone();
            swapped[0] = 1;
            wrong_handler.observe(key, &swapped).unwrap();
        } else {
            wrong_handler.observe(key, record).unwrap();
        }
        if *key != request_reverse {
            missing_reverse.observe(key, record).unwrap();
        }
        if *key == request_key {
            let mut transformed = record.clone();
            transformed[0] = Kind::Normal as u8;
            wrong_head.observe(key, &transformed).unwrap();
        } else {
            wrong_head.observe(key, record).unwrap();
        }
    }
    for mut bad in [wrong_handler, missing_reverse, wrong_head] {
        accept(&mut bad, &claims);
        expect_corrupt(bad.verify(Key::Drain(token), &promises));
    }
}

#[test]
fn private_handlers_and_drain_tokens_cannot_alias_scheduler_cells() {
    let rows = guest_rows();
    let (promises, claims) = attested_claims(&rows);
    let (token, _, _) = token(&rows);
    let private_handler = claims[0].2.owner;
    let value = PointKey {
        space: Space::Execution,
        key: [crate::heap::promise::VALUE_PREFIX, &token.to_be_bytes()].concat(),
    };
    let mut token_alias = build(&rows);
    token_alias
        .observe(&value, &encode_value(&Value::Undefined))
        .unwrap();
    accept(&mut token_alias, &claims);
    expect_corrupt(token_alias.verify(Key::Drain(token), &promises));

    let mut object_alias = build(&rows);
    let mut extra_value = value;
    let position = extra_value.key.len() - 8;
    extra_value.key[position..].copy_from_slice(&u64::MAX.to_be_bytes());
    object_alias
        .observe(&extra_value, &encode_value(&Value::Object(private_handler)))
        .unwrap();
    accept(&mut object_alias, &claims);
    expect_corrupt(object_alias.verify(Key::Handler(private_handler), &promises));
    expect_corrupt(object_alias.verify(Key::Drain(token), &promises));
}
