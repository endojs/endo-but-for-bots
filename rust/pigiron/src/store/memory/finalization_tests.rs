use super::*;
use crate::{
    heap::{
        encode_value,
        finalization_cells::{
            allocation_key, cell_key, encode_owner_state, held_key, owner_state_key, CellFrame,
        },
        ObjectId, Value, FINALIZATION_REGISTRY_TAG,
    },
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{FinalizationTokenIndexHit, FinalizationTokenRange, FINALIZATION_CELLS_FORMAT},
    vm::{create_finalization_cells_compartment, run_delivery, DeliveryProgress},
};
use core::num::NonZeroU64;

fn cell(id: u64) -> NonZeroU64 {
    NonZeroU64::new(id).unwrap()
}

fn range(owner: u64, token: &[u8]) -> FinalizationTokenRange {
    FinalizationTokenRange::new(ObjectId::from(cell(owner)), token).unwrap()
}

fn next(revision: &str) -> NextHead {
    NextHead {
        revision: revision.into(),
        format_version: FINALIZATION_CELLS_FORMAT.into(),
        consumer: Vec::new(),
    }
}

fn hit(
    group: &mut MemoryGroup<'_>,
    range: &FinalizationTokenRange,
    after: Option<NonZeroU64>,
) -> Option<NonZeroU64> {
    group
        .seek_finalization_token(range, after)
        .unwrap()
        .map(|hit| {
            range
                .decode_index(&hit.key, &hit.marker, NonZeroU64::MAX)
                .unwrap()
        })
}

fn seed(store: &MemoryStore, many: bool) -> ObjectId {
    let mut group = store.begin(None).unwrap();
    create_finalization_cells_compartment(&mut group, 1, &[]).unwrap();
    let prefix = "const registry = new FinalizationRegistry(() => {}); const target = {};";
    let source = if many {
        let chunk = "a".repeat(32_768);
        format!(
            "{prefix}
             for (let i = 0; i < 512; i++) registry.register(target, i, FinalizationRegistry);
             const chunk = '{chunk}';
             registry.register(target, chunk + chunk, FinalizationRegistry);
             registry.register(target, 514, FinalizationRegistry.prototype);"
        )
    } else {
        format!("{prefix} registry.register(target, undefined, FinalizationRegistry);")
    };
    let profile = ScriptProfile::FinalizationRegistry68;
    let artifact = compile_artifact_for_profile(&source, profile).unwrap();
    install_for_profile(&mut group, 1, &artifact, profile).unwrap();
    assert!(matches!(
        run_delivery(&mut group, 1, &source, 2_000_000).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    let published = group.commit(next("seed"), &[]);
    assert!(
        matches!(published, Publication::Committed(_)),
        "{published:?}"
    );
    let image = store.image.borrow();
    let (header, _) = image
        .records
        .iter()
        .find(|(key, bytes)| {
            key.space == super::super::Space::Heap
                && matches!(key.key.as_slice(), [1, owner @ ..] if owner.len() == 8)
                && bytes.as_slice() == [FINALIZATION_REGISTRY_TAG]
        })
        .expect("guest constructor published a registry");
    ObjectId::read(&header.key[1..]).unwrap()
}

fn token_for(owner: ObjectId) -> FinalizationTokenRange {
    FinalizationTokenRange::new(owner, b"\x07\x11FinalizationRegistry").unwrap()
}

#[test]
fn token_seek_skips_masked_rows_and_preserves_delivery_boundaries() {
    let store = MemoryStore::new();
    let mut prior = store.begin(None).unwrap();
    let token = range(1, b"\x07\x11FinalizationRegistry");
    assert_eq!(
        prior
            .seek_finalization_token(&token, None)
            .err()
            .unwrap()
            .kind,
        StoreErrorKind::UnsupportedFormat
    );
    prior.discard().unwrap();
    let owner = seed(&store, true);
    let token = token_for(owner);
    let neighboring =
        FinalizationTokenRange::new(owner, b"\x07\x11FinalizationRegistry.prototype").unwrap();
    let unrelated = neighboring.index_key(cell(514));
    // Corrupt a neighboring index row to prove the selected range neither
    // visits nor copies it.
    store
        .image
        .borrow_mut()
        .records
        .insert(unrelated, vec![0; 131_073]);
    let held = held_key(owner, cell(513));
    let mut group = store.begin(Some("seed")).unwrap();
    assert!(!group.supports_consumer_message_delivery());
    assert_eq!(hit(&mut group, &token, None), Some(cell(1)));

    group.begin_delivery().unwrap();
    let deletes: Vec<_> = (1..=512)
        .map(|id| Change::Delete(token.index_key(cell(id))))
        .collect();
    group.stage(&deletes, &[]).unwrap();
    assert_eq!(hit(&mut group, &token, None), Some(cell(513)));
    assert_eq!(hit(&mut group, &token, Some(cell(1))), Some(cell(513)));
    assert_eq!(hit(&mut group, &token, Some(cell(513))), None);
    group.finish_delivery().unwrap();

    group.begin_delivery().unwrap();
    group
        .stage(
            &[
                Change::Delete(token.index_key(cell(513))),
                Change::Delete(held.clone()),
                Change::Put(token.index_key(cell(1)), TOKEN_INDEX_MARKER.to_vec()),
            ],
            &[],
        )
        .unwrap();
    assert_eq!(hit(&mut group, &token, None), Some(cell(1)));
    assert_eq!(hit(&mut group, &token, Some(cell(1))), None);
    assert_eq!(group.read_finalization_held_len(&held).unwrap(), None);
    group.discard_delivery().unwrap();
    assert_eq!(hit(&mut group, &token, None), Some(cell(513)));
    assert_eq!(
        group.read_finalization_held_len(&held).unwrap(),
        Some(131_073)
    );

    group.discard().unwrap();
    let mut group = store.begin(Some("seed")).unwrap();
    assert_eq!(hit(&mut group, &token, None), Some(cell(1)));
}

#[test]
fn token_seek_visibility_follows_pending_publication_and_reports_malformed_rows() {
    let store = MemoryStore::new();
    let owner = seed(&store, false);
    let token = token_for(owner);
    let key = token.index_key(cell(1));

    for (revision, publish) in [("aborted", false), ("published", true)] {
        let mut group = store.begin(Some("seed")).unwrap();
        group
            .stage_group(&token.deletion_keys(cell(1)).map(Change::Delete))
            .unwrap();
        store.inject_fault(MemoryFault::PendingPublication);
        assert!(matches!(
            group.commit(next(revision), &[]),
            Publication::Indeterminate(_)
        ));
        assert!(store.settle_pending(publish));
        let mut group = store
            .begin(Some(if publish { revision } else { "seed" }))
            .unwrap();
        assert_eq!(hit(&mut group, &token, None), (!publish).then_some(cell(1)));
    }

    let mut group = store.begin(Some("published")).unwrap();
    group.begin_delivery().unwrap();
    group
        .stage(
            &[Change::Put(
                token.start.clone(),
                TOKEN_INDEX_MARKER.to_vec(),
            )],
            &[],
        )
        .unwrap();
    assert_eq!(
        group
            .seek_finalization_token(&token, None)
            .err()
            .unwrap()
            .kind,
        StoreErrorKind::Corrupt
    );
    let mut reopened = store.begin(Some("published")).unwrap();
    assert_eq!(hit(&mut reopened, &token, None), None);

    store.inject_fault(MemoryFault::StageWrite);
    assert_eq!(
        reopened
            .stage_group(&[Change::Put(key, TOKEN_INDEX_MARKER.to_vec())])
            .unwrap_err()
            .kind,
        StoreErrorKind::Storage
    );
    let mut reopened = store.begin(Some("published")).unwrap();
    assert_eq!(hit(&mut reopened, &token, None), None);
}

#[test]
fn delivery_count_overflow_restores_token_visibility() {
    let store = MemoryStore::new();
    let token = token_for(seed(&store, false));
    let first = token.index_key(cell(1));
    let mut group = store.begin(Some("seed")).unwrap();
    group.completed = u64::MAX;
    group.begin_delivery().unwrap();
    group.stage(&[Change::Delete(first)], &[]).unwrap();
    assert_eq!(hit(&mut group, &token, None), None);
    assert_eq!(
        group.finish_delivery().unwrap_err().kind,
        StoreErrorKind::Storage
    );

    let mut reopened = store.begin(Some("seed")).unwrap();
    assert_eq!(hit(&mut reopened, &token, None), Some(cell(1)));
}

#[test]
fn bounded_adapter_row_checks_exact_prefix_and_widths() {
    let token = range(1, b"\x07\x11FinalizationRegistry");
    let other = range(2, b"\x07\x11FinalizationRegistry");
    let key = token.index_key(NonZeroU64::MAX);
    assert!(token.start() < &key);
    assert!(&key < token.end());
    assert_eq!(key.key.len(), token.index_key_width());
    assert!(FinalizationTokenIndexHit::from_bounded_row(
        &token,
        key.clone(),
        vec![1; FinalizationTokenIndexHit::MARKER_WIDTH],
    )
    .is_ok());
    for (bad_key, marker) in [
        (key, vec![1, 0]),
        (token.start().clone(), vec![1]),
        (other.index_key(NonZeroU64::MAX), vec![1]),
    ] {
        assert_eq!(
            FinalizationTokenIndexHit::from_bounded_row(&token, bad_key, marker)
                .err()
                .unwrap()
                .kind,
            StoreErrorKind::Corrupt
        );
    }
}

fn rejects_publication(group: MemoryGroup<'_>, expected: &str) {
    let Publication::Failed(error) = group.commit(next("rejected"), &[]) else {
        panic!("expected publication failure: {expected}");
    };
    assert_eq!(error.kind, StoreErrorKind::Corrupt, "{error}");
    assert!(error.diagnostic.contains(expected), "{error}");
}

#[test]
fn publication_rejects_orphans_and_previously_issued_ordinals() {
    let store = MemoryStore::new();
    let owner = seed(&store, false);
    let token = token_for(owner);
    let [active, held, index] = token.deletion_keys(cell(1));
    for (key, expected) in [
        (active, "orphan finalization held"),
        (held.clone(), "missing or mismatched finalization held"),
        (index, "missing weak reference companion"),
        (
            owner_state_key(owner),
            "cannot replace finalization owner state",
        ),
    ] {
        let mut group = store.begin(Some("seed")).unwrap();
        group.stage_group(&[Change::Delete(key)]).unwrap();
        rejects_publication(group, expected);
    }
    let mut group = store.begin(Some("seed")).unwrap();
    group.stage_group(&[Change::Put(held, vec![0])]).unwrap();
    rejects_publication(group, "cannot reuse finalization cell identity");
}

fn deliver(group: &mut MemoryGroup<'_>, source: &str) {
    let profile = ScriptProfile::FinalizationRegistry68;
    let artifact = compile_artifact_for_profile(source, profile).unwrap();
    install_for_profile(group, 1, &artifact, profile).unwrap();
    assert!(matches!(
        run_delivery(group, 1, source, 100_000).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
}

fn stage_registry(group: &mut MemoryGroup<'_>) -> ObjectId {
    deliver(group, "const second = new FinalizationRegistry(() => {});");
    let (header, _) = group
        .sealed
        .iter()
        .find(|(_, bytes)| bytes.as_deref() == Some(&[FINALIZATION_REGISTRY_TAG]))
        .expect("staged guest registry brand");
    ObjectId::read(&header.key[1..]).unwrap()
}

#[test]
fn publication_preserves_ephemeral_ordinals_and_rejects_allocator_gaps() {
    let store = MemoryStore::new();
    let owner = seed(&store, false);
    let token = token_for(owner);
    let mut group = store.begin(Some("seed")).unwrap();
    group
        .stage_group(&[Change::Put(allocation_key(), 2u64.to_be_bytes().to_vec())])
        .unwrap();
    rejects_publication(group, "missing finalization cell allocation edits");

    let mut group = store.begin(Some("seed")).unwrap();
    deliver(
        &mut group,
        "
        registry.register(target, 1, FinalizationRegistry);
        if (!registry.unregister(FinalizationRegistry)) throw 'missing token';
    ",
    );
    let published = group.commit(next("ephemeral"), &[]);
    assert!(
        matches!(published, Publication::Committed(_)),
        "{published:?}"
    );
    let mut group = store.begin(Some("ephemeral")).unwrap();
    assert_eq!(hit(&mut group, &token, None), None);
    deliver(
        &mut group,
        "registry.register(target, 1, FinalizationRegistry);",
    );
    assert_eq!(hit(&mut group, &token, None), Some(cell(3)));
    let published = group.commit(next("third"), &[]);
    assert!(
        matches!(published, Publication::Committed(_)),
        "{published:?}"
    );
}

fn tokenless_cell(owner: ObjectId, id: NonZeroU64, held: Vec<u8>) -> [Change; 2] {
    let target = b"\x07\x11FinalizationRegistry";
    [
        Change::Put(
            cell_key(owner, id),
            CellFrame::encode(target, None, held.len()).unwrap(),
        ),
        Change::Put(held_key(owner, id), held),
    ]
}

#[test]
fn publication_checks_cross_owner_uniqueness_held_references_and_new_owner_realm() {
    let store = MemoryStore::new();
    let owner = seed(&store, false);
    let two = cell(2);

    let mut group = store.begin(Some("seed")).unwrap();
    let second = stage_registry(&mut group);
    let mut duplicate = vec![Change::Put(
        allocation_key(),
        two.get().to_be_bytes().to_vec(),
    )];
    duplicate.extend(tokenless_cell(owner, two, vec![0]));
    duplicate.extend(tokenless_cell(second, two, vec![0]));
    group.stage_group(&duplicate).unwrap();
    rejects_publication(group, "cannot reuse finalization cell identity");

    let mut group = store.begin(Some("seed")).unwrap();
    group
        .stage_group(&[Change::Put(
            allocation_key(),
            two.get().to_be_bytes().to_vec(),
        )])
        .unwrap();
    let unissued = ObjectId::from(NonZeroU64::MAX);
    group
        .stage_group(&tokenless_cell(
            owner,
            two,
            encode_value(&Value::Object(unissued)),
        ))
        .unwrap();
    rejects_publication(group, "exceeds object allocation frontier");

    let mut group = store.begin(Some("seed")).unwrap();
    let second = stage_registry(&mut group);
    let callback = b"\x07\x11FinalizationRegistry.prototype.register";
    group
        .stage_group(&[Change::Put(
            owner_state_key(second),
            encode_owner_state(999, callback).unwrap(),
        )])
        .unwrap();
    rejects_publication(group, "missing weak reference companion");
}

#[test]
fn registration_image_checks_all_pairs_and_cross_owner_identity() {
    let store = MemoryStore::new();
    let owner = seed(&store, false);
    let token = token_for(owner);
    let [active, held, index] = token.deletion_keys(cell(1));
    let mut group = store.begin(Some("seed")).unwrap();
    let second = stage_registry(&mut group);
    assert!(matches!(
        group.commit(next("two-owners"), &[]),
        Publication::Committed(_)
    ));
    let head = store.snapshot().unwrap().unwrap();
    store.verify_finalization_registration_image(&head).unwrap();

    let mut group = store.begin(Some("two-owners")).unwrap();
    group.stage_group(&[Change::Delete(held.clone())]).unwrap();
    store.verify_finalization_registration_image(&head).unwrap();
    group.discard().unwrap();

    for key in [
        active.clone(),
        held.clone(),
        index.clone(),
        owner_state_key(owner),
        crate::heap::object_key(owner, 1),
        allocation_key(),
    ] {
        let saved = store.image.borrow_mut().records.remove(&key).unwrap();
        assert_eq!(
            store
                .verify_finalization_registration_image(&head)
                .unwrap_err()
                .kind,
            StoreErrorKind::Corrupt,
            "{key:?}"
        );
        store.image.borrow_mut().records.insert(key, saved);
    }

    let other = token_for(second);
    let mut edits = Vec::new();
    {
        let mut image = store.image.borrow_mut();
        for (source, dest) in [active, held, index]
            .into_iter()
            .zip(other.deletion_keys(cell(1)))
        {
            let value = image.records.get(&source).unwrap().clone();
            image.records.insert(dest.clone(), value);
            edits.push(dest);
        }
    }
    let error = store
        .verify_finalization_registration_image(&head)
        .unwrap_err();
    assert_eq!(error.kind, StoreErrorKind::Corrupt);
    assert!(
        error
            .diagnostic
            .contains("cannot reuse finalization cell identity"),
        "{error}"
    );
    for key in edits {
        store.image.borrow_mut().records.remove(&key);
    }
    store.verify_finalization_registration_image(&head).unwrap();
}

#[test]
fn publication_accepts_ordinary_call_roles_for_native_heap_callbacks() {
    let store = MemoryStore::new();
    seed(&store, false);
    let mut group = store.begin(Some("seed")).unwrap();
    deliver(
        &mut group,
        "
        const compartments = new FinalizationRegistry(Compartment);
        let resolver;
        new Promise(resolve => { resolver = resolve; });
        const promises = new FinalizationRegistry(resolver);
        let finallyCallback;
        const promise = Promise.resolve(0);
        promise.then = function (fulfilled) { finallyCallback = fulfilled; };
        promise.finally(() => {});
        const wrap = new FinalizationRegistry(finallyCallback);
        const proxied = new FinalizationRegistry(new Proxy(() => {}, {}));
    ",
    );
    let published = group.commit(next("callbacks"), &[]);
    assert!(
        matches!(published, Publication::Committed(_)),
        "{published:?}"
    );
    let head = store.snapshot().unwrap().unwrap();
    store.verify_finalization_registration_image(&head).unwrap();
}
