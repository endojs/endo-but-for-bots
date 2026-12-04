use crate::{
    heap::finalization_reachability::{drain_relationships, promise_relationships},
    program_wire::{compile_artifact_for_profile, install_for_profile, load_for_profile},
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
        const kept = {};
        const waiting = new Promise(() => {});
        const iterable = {
            [Symbol.asyncIterator]() { return this; },
            next() { return waiting; }
        };
        function* sync() { return { ...kept, later: yield 1 }; }
        const a = sync();
        a.next();
        async function* delegated() { yield* iterable; }
        const b = delegated();
        b.next();
        async function* parked() { yield 1; }
        const c = parked();
        c.next();
    "#;
    let artifact = compile_artifact_for_profile(script, PROFILE).unwrap();
    install_for_profile(&mut group, 0, &artifact, PROFILE).unwrap();
    let progress = run_delivery(&mut group, 0, script, 250_000).unwrap();
    assert!(
        matches!(progress, DeliveryProgress::Quiescent { .. }),
        "{progress:?}"
    );

    let source = group.finalization_inventory().unwrap();
    let allowance = Budget {
        record_operations: 32,
        logical_bytes: 1_048_640,
    };
    let mut cursor = None;
    let mut rows = Vec::new();
    loop {
        match source
            .next_point(cursor.as_ref(), allowance)
            .outcome
            .unwrap()
        {
            InventoryResult::Point {
                cursor: next,
                value,
            } => {
                rows.push((next.key().clone(), value));
                cursor = Some(next);
            }
            InventoryResult::Exhausted => return rows,
            InventoryResult::Deferred => panic!("fixture must fit the allowance"),
        }
    }
}

fn observe(rows: &Rows) -> (Image, async_sites::Image) {
    let mut frame = Image::default();
    let mut site = async_sites::Image::default();
    for (key, record) in rows {
        frame.observe(key, record).unwrap();
        site.observe(key, record).unwrap();
    }
    (frame, site)
}

fn attested_owners(original: &Rows, image: &mut Image, attach_resume: bool) {
    let mut promises = promise_relationships::Image::default();
    let mut generators = drain_relationships::Image::default();
    for (key, record) in original {
        generators.observe(key, record).unwrap();
        promises.observe(key, record).unwrap();
    }
    let mut cursor = None;
    while let Some(key) = generators.next_key(cursor) {
        match generators.verify(key, &promises).unwrap() {
            drain_relationships::Joined::NeedsActivation {
                generator,
                activation,
            } => {
                image.accept_activation(generator, activation).unwrap();
            }
            drain_relationships::Joined::Request {
                generator,
                ordinal,
                kind,
                ..
            } => {
                image.accept_request(generator, ordinal, kind).unwrap();
            }
            _ => {}
        }
        cursor = Some(key);
    }
    if attach_resume {
        let mut cursor = None;
        while let Some(key) = promises.next_key(cursor) {
            if let promise_relationships::Joined::NeedsContinuation {
                promise,
                index,
                home,
                continuation,
            } = promises.verify(key).unwrap()
            {
                image
                    .accept_resume(continuation, promise, index, home)
                    .unwrap();
            }
            cursor = Some(key);
        }
    }
}

fn verify(
    rows: &Rows,
    image: &mut Image,
    sites: &async_sites::Image,
    key: Key,
) -> Result<(), StoreError> {
    let bytes = image.required_code(key)?.map(|header| {
        rows.iter()
            .find(|(key, _)| key.space == Space::Code && key.key == header.artifact)
            .expect("frame artifact is in inventory")
            .1
            .as_slice()
    });
    let program = bytes.map(|code| load_for_profile(code, PROFILE).unwrap());
    image.verify(key, program.as_ref(), sites)
}

fn async_id(key: &PointKey, prefix: &[u8]) -> u64 {
    nonzero_word(key.key.strip_prefix(prefix).unwrap()).unwrap()
}

fn expect_corrupt(result: Result<(), StoreError>) {
    assert_eq!(result.unwrap_err().kind, StoreErrorKind::Corrupt);
}

#[test]
fn guest_sync_literal_async_delegate_and_parked_generator_all_join() {
    let rows = guest_rows();
    let (mut image, sites) = observe(&rows);
    attested_owners(&rows, &mut image, true);
    let reverse = rows
        .iter()
        .find_map(
            |(key, record)| match generator_slots::decode_point(key, record).unwrap() {
                Some(generator_slots::Role::LiteralOwner { target, .. }) => Some(target),
                _ => None,
            },
        )
        .unwrap();
    expect_corrupt(verify(&rows, &mut image, &sites, Key::Reverse(reverse)));
    let mut cursor = None;
    let mut frames = Vec::new();
    let mut reverses = 0;
    while let Some(key) = image.next_key(cursor) {
        verify(&rows, &mut image, &sites, key).unwrap();
        if let Key::Frame(owner) = key {
            frames.push(owner);
        }
        reverses += usize::from(matches!(key, Key::Reverse(_)));
        cursor = Some(key);
    }
    assert_eq!(frames.len(), 3);
    assert_eq!(
        frames
            .iter()
            .filter(|id| matches!(id, LocalNode::Object(_)))
            .count(),
        1
    );
    assert_eq!(
        frames
            .iter()
            .filter(|id| matches!(id, LocalNode::Continuation(_)))
            .count(),
        2
    );
    assert_eq!(reverses, 1);
}

#[test]
fn async_delegate_offset_must_match_the_verified_frame_site() {
    let rows = guest_rows();
    let mut changed = rows.clone();
    let (key, delegate) = changed
        .iter_mut()
        .find(|(key, _)| {
            key.space == Space::Execution
                && key.key.starts_with(b"script-async-generator-delegate/")
        })
        .unwrap();
    let continuation = async_id(key, b"script-async-generator-delegate/");
    let offset = u32::from_be_bytes(delegate[..4].try_into().unwrap());
    delegate[..4].copy_from_slice(&(offset ^ 1).to_be_bytes());

    let (mut image, sites) = observe(&changed);
    attested_owners(&rows, &mut image, true);
    expect_corrupt(verify(
        &rows,
        &mut image,
        &sites,
        Key::Frame(LocalNode::Continuation(continuation)),
    ));
}

#[test]
fn stale_completed_sync_brand_and_crossed_literal_reverse_fail() {
    let rows = guest_rows();
    let mut stale = rows.clone();
    let (reverse_key, _) = rows
        .iter()
        .find(|(key, record)| {
            key.space == Space::Execution
                && key.key.starts_with(b"script-object-literal-owner/")
                && record.first() == Some(&1)
        })
        .unwrap();
    let reverse_target =
        ObjectId::read(&reverse_key.key[b"script-object-literal-owner/".len()..]).unwrap();
    let owner = rows
        .iter()
        .find_map(
            |(key, record)| match generator_slots::decode_point(key, record).unwrap() {
                Some(generator_slots::Role::LiteralOwner {
                    owner: SuspensionId::Generator(id),
                    ..
                }) => Some(id),
                _ => None,
            },
        )
        .unwrap();
    let object_key = crate::heap::object_key(owner, 1);
    let (_, brand) = stale
        .iter_mut()
        .find(|(key, _)| *key == object_key)
        .unwrap();
    *brand = Object::Generator(GeneratorStatus::Completed).encode();
    let (mut image, sites) = observe(&stale);
    attested_owners(&rows, &mut image, true);
    expect_corrupt(verify(
        &rows,
        &mut image,
        &sites,
        Key::Frame(LocalNode::Object(owner)),
    ));

    let mut crossed = rows.clone();
    let (_, record) = crossed
        .iter_mut()
        .find(|(key, _)| key == reverse_key)
        .unwrap();
    let index = u32::from_be_bytes(record[9..].try_into().unwrap());
    record[9..].copy_from_slice(&(index + 1).to_be_bytes());
    let (mut image, sites) = observe(&crossed);
    attested_owners(&rows, &mut image, true);
    verify(
        &rows,
        &mut image,
        &sites,
        Key::Frame(LocalNode::Object(owner)),
    )
    .unwrap();
    expect_corrupt(verify(
        &rows,
        &mut image,
        &sites,
        Key::Slot(LocalNode::Object(owner), Family::Literal, index),
    ));
    expect_corrupt(verify(
        &rows,
        &mut image,
        &sites,
        Key::Reverse(reverse_target),
    ));
}

#[test]
fn executing_generator_needs_its_exact_pending_reaction_and_parked_one_cannot_own_it() {
    let rows = guest_rows();
    let (await_key, await_record) = rows
        .iter()
        .find(|(key, _)| {
            key.space == Space::Execution
                && key.key.starts_with(b"script-async-generator-await-owner/")
        })
        .unwrap();
    let executing = async_id(await_key, b"script-async-generator-await-owner/");
    let parked = rows
        .iter()
        .find_map(|(key, record)| {
            let id = key.key.strip_prefix(b"script-async-generator-frame/")?;
            let frame = FrameHeader::decode(record).unwrap();
            (frame.mode == AsyncGeneratorMode::PlainRequest).then(|| nonzero_word(id).unwrap())
        })
        .unwrap();

    let (mut missing, sites) = observe(&rows);
    attested_owners(&rows, &mut missing, false);
    expect_corrupt(verify(
        &rows,
        &mut missing,
        &sites,
        Key::Frame(LocalNode::Continuation(executing)),
    ));

    let awaited = AwaitOwner::decode(await_record).unwrap();
    let ResumeOwner::PendingReaction(index) = awaited.owner else {
        panic!("non-quiescent fixture")
    };
    let (mut stale, sites) = observe(&rows);
    attested_owners(&rows, &mut stale, true);
    stale
        .accept_resume(parked, awaited.awaited.0, index, 0)
        .unwrap();
    expect_corrupt(verify(
        &rows,
        &mut stale,
        &sites,
        Key::Frame(LocalNode::Continuation(parked)),
    ));

    let mut runnable = await_record.clone();
    runnable[8] = 1;
    assert_eq!(
        Image::default()
            .observe(await_key, &runnable)
            .unwrap_err()
            .kind,
        StoreErrorKind::Corrupt
    );
}
