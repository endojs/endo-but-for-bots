use crate::{
    heap::finalization_reachability::{promise_relationships, PROFILE},
    program_wire::{compile_artifact_for_profile, install_for_profile},
    store::{
        finalization_inventory::{Budget, FinalizationInventorySource, InventoryResult},
        MemoryStore, Space, Store, StoreErrorKind,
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
        const kept = {};
        async function literal() { return { ...kept, later: await waiting }; }
        async function close() {
            const stream = {
                [Symbol.asyncIterator]() { return this; },
                next() { return Promise.resolve({ done: false, value: 1 }); },
                return() { return waiting; }
            };
            for await (const value of stream) break;
        }
        async function* generator() { await waiting; yield 1; }
        literal();
        close();
        generator().next();
    "#;
    let artifact = compile_artifact_for_profile(script, PROFILE).unwrap();
    install_for_profile(&mut group, 0, &artifact, PROFILE).unwrap();
    let progress = run_delivery(&mut group, 0, script, 200_000).unwrap();
    assert!(
        matches!(progress, DeliveryProgress::Quiescent { .. }),
        "{progress:?}"
    );

    let source = group.finalization_inventory().unwrap();
    let budget = Budget {
        record_operations: 32,
        logical_bytes: 1_048_640,
    };
    let mut after = None;
    let mut rows = Vec::new();
    loop {
        match source.next_point(after.as_ref(), budget).outcome.unwrap() {
            InventoryResult::Point { cursor, value } => {
                rows.push((cursor.key().clone(), value));
                after = Some(cursor);
            }
            InventoryResult::Exhausted => return rows,
            InventoryResult::Deferred => panic!("guest fixture should fit allowance"),
        }
    }
}

fn frames(rows: &Rows) -> Image {
    let mut image = Image::default();
    for (key, value) in rows {
        image.observe(key, value).unwrap();
    }
    image
}

fn resumes(rows: &Rows) -> Vec<(u64, Resume)> {
    let mut promises = promise_relationships::Image::default();
    for (key, value) in rows {
        promises.observe(key, value).unwrap();
    }
    let mut result = Vec::new();
    let mut after = None;
    while let Some(key) = promises.next_key(after) {
        if let promise_relationships::Joined::NeedsContinuation {
            promise,
            index,
            home,
            continuation,
        } = promises.verify(key).unwrap()
        {
            result.push((
                continuation,
                Resume {
                    promise,
                    index,
                    home,
                },
            ));
        }
        after = Some(key);
    }
    result
}

fn attach(image: &mut Image, resumes: &[(u64, Resume)]) {
    for &(id, resume) in resumes {
        image
            .accept_resume(resume.promise, resume.index, resume.home, id)
            .unwrap();
    }
}

fn assert_corrupt(result: Result<Joined, StoreError>) {
    assert_eq!(result.unwrap_err().kind, StoreErrorKind::Corrupt);
}

#[test]
fn guest_promise_joins_distinguish_ordinary_frame_and_generator_obligations() {
    let rows = guest_rows();
    let resumes = resumes(&rows);
    assert_eq!(resumes.len(), 3);
    let mut image = frames(&rows);
    attach(&mut image, &resumes);

    let mut sites = Vec::new();
    let mut generators = Vec::new();
    let mut closes = 0;
    let mut reverse = 0;
    let mut after = None;
    while let Some(key) = image.next_key(after) {
        assert!(after.is_none_or(|earlier| earlier < key));
        match image.verify(key).unwrap() {
            Joined::NeedsSite {
                continuation,
                header,
            } => sites.push((continuation, header)),
            Joined::NeedsAsyncGeneratorOwner { continuation, .. } => generators.push(continuation),
            Joined::NoEdges => {}
        }
        closes += usize::from(matches!(key, Key::IteratorClose(_)));
        reverse += usize::from(matches!(key, Key::LiteralOwner(_)));
        after = Some(key);
    }
    assert_eq!(sites.len(), 2);
    assert_eq!(generators.len(), 1);
    assert_eq!(closes, 1);
    assert_eq!(reverse, 1);
    assert!(sites
        .iter()
        .any(|(_, header)| header.await_offset & ASYNC_CLOSE_BIT != 0));
    assert!(sites.iter().any(|(_, header)| header.literal_count == 1));
    assert!(sites.iter().all(|(id, _)| !generators.contains(id)));
}

#[test]
fn frame_join_refuses_missing_reaction_and_wrong_home_or_duplicate_claims() {
    let rows = guest_rows();
    let resumes = resumes(&rows);
    let (id, header) = rows
        .iter()
        .find_map(
            |(key, record)| match async_frames::decode_point(key, record).unwrap() {
                Some(Role::Frame {
                    continuation,
                    header,
                }) => Some((continuation.0, header)),
                _ => None,
            },
        )
        .unwrap();
    let &(_, resume) = resumes.iter().find(|(owner, _)| *owner == id).unwrap();
    let mut image = frames(&rows);
    assert_corrupt(image.verify(Key::Frame(id)));
    image
        .accept_resume(resume.promise, resume.index, header.home.0 + 1, id)
        .unwrap();
    assert_corrupt(image.verify(Key::Frame(id)));
    assert_eq!(
        image
            .accept_resume(resume.promise, resume.index, header.home.0, id)
            .unwrap_err()
            .kind,
        StoreErrorKind::Corrupt,
    );
}

#[test]
fn frame_join_detects_surplus_coordinates_even_with_equal_counts() {
    let rows = guest_rows();
    let resumes = resumes(&rows);
    let (id, header) = rows
        .iter()
        .find_map(
            |(key, record)| match async_frames::decode_point(key, record).unwrap() {
                Some(Role::Frame {
                    continuation,
                    header,
                }) if header.literal_count != 0 => Some((continuation.0, header)),
                _ => None,
            },
        )
        .unwrap();
    let root = [b"script-async/".as_slice(), &id.to_be_bytes()].concat();
    let slot = [
        b"script-async-value/".as_slice(),
        &id.to_be_bytes(),
        &0u32.to_be_bytes(),
    ]
    .concat();
    let extent = 2 + header.operand_count + header.saved_completion_count;
    let mut image = Image::default();
    for (key, record) in &rows {
        let mut key = key.clone();
        if key.space == Space::Execution && key.key == slot {
            let index = key.key.len() - 4;
            key.key[index..].copy_from_slice(&extent.to_be_bytes());
        }
        image.observe(&key, record).unwrap();
    }
    attach(&mut image, &resumes);
    assert_corrupt(image.verify(Key::Frame(id)));
    assert_corrupt(image.verify(Key::Slot(id, SlotFamily::Value, extent)));

    let mut missing_root = Image::default();
    for (key, record) in &rows {
        if key.space != Space::Root || key.key != root {
            missing_root.observe(key, record).unwrap();
        }
    }
    attach(&mut missing_root, &resumes);
    assert_corrupt(missing_root.verify(Key::Frame(id)));

    let mut missing_slot = Image::default();
    for (key, record) in &rows {
        if key.space != Space::Execution || key.key != slot {
            missing_slot.observe(key, record).unwrap();
        }
    }
    attach(&mut missing_slot, &resumes);
    assert_corrupt(missing_slot.verify(Key::Frame(id)));
}

#[test]
fn reverse_literal_owner_and_close_points_require_their_exact_forward_companions() {
    let rows = guest_rows();
    let resumes = resumes(&rows);
    let mut wrong_owner = Image::default();
    let mut missing_close = Image::default();
    let mut reverse = None;
    let mut close = None;
    for (key, record) in &rows {
        match async_frames::decode_point(key, record).unwrap() {
            Some(Role::LiteralOwner {
                target,
                continuation,
                ..
            }) => {
                let wrong_slot = [&continuation.0.to_be_bytes()[..], &1u32.to_be_bytes()].concat();
                wrong_owner.observe(key, &wrong_slot).unwrap();
                missing_close.observe(key, record).unwrap();
                reverse = Some((target, continuation.0));
            }
            Some(Role::IteratorClose { continuation, .. }) => {
                wrong_owner.observe(key, record).unwrap();
                close = Some(continuation.0);
            }
            _ => {
                wrong_owner.observe(key, record).unwrap();
                missing_close.observe(key, record).unwrap();
            }
        }
    }
    attach(&mut wrong_owner, &resumes);
    attach(&mut missing_close, &resumes);
    let (target, id) = reverse.unwrap();
    assert_corrupt(wrong_owner.verify(Key::LiteralOwner(target)));
    assert_corrupt(wrong_owner.verify(Key::Slot(id, SlotFamily::Literal, 0)));
    assert_corrupt(missing_close.verify(Key::Frame(close.unwrap())));
}
