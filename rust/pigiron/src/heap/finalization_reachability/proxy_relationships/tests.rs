use super::*;

use pigiron_proxy_record::{ObjectReference, ProxyRecord, MAX_RECORD_BYTES};
use pigiron_proxy_slots::{ProxyLinks, ProxySlots, RevokerSlot};

use crate::{
    heap::{object_key, property_key, Heap, Value},
    program_wire::{compile_artifact_for_profile, install_for_profile},
    store::{
        finalization_inventory::{Budget, FinalizationInventorySource, InventoryResult},
        memory::MemoryGroup,
        MemoryStore, Store, StoreErrorKind,
    },
    vm::{
        compartment_global, create_finalization_cells_compartment, run_delivery, DeliveryProgress,
        Endowment,
    },
};

fn id(number: u64) -> ObjectId {
    ObjectId::read(&number.to_be_bytes()).unwrap()
}

fn bytes(record: ProxyRecord<'_>) -> Vec<u8> {
    let mut out = [0; MAX_RECORD_BYTES];
    let length = pigiron_proxy_record::encode(&record, &mut out).unwrap();
    out[..length].to_vec()
}

fn heap_ref(number: u64) -> ObjectReference<'static> {
    ObjectReference::Heap(id(number).nonzero().unwrap())
}

fn live(kind: ProxyKind, target: ObjectReference<'_>, handler: ObjectReference<'_>) -> Vec<u8> {
    bytes(ProxyRecord::Proxy(ProxySlots {
        kind,
        links: ProxyLinks::Live { target, handler },
    }))
}

fn revoked(kind: ProxyKind) -> Vec<u8> {
    bytes(ProxyRecord::Proxy(ProxySlots {
        kind,
        links: ProxyLinks::Revoked,
    }))
}

fn revoker(proxy: u64) -> Vec<u8> {
    bytes(ProxyRecord::Revoker(RevokerSlot::Active(
        id(proxy).nonzero().unwrap(),
    )))
}

fn frontier(image: &mut Image, value: u64) {
    image
        .observe(
            &PointKey {
                space: Space::Allocation,
                key: OBJECT_ALLOCATION_KEY.to_vec(),
            },
            &value.to_be_bytes(),
        )
        .unwrap();
}

fn header(image: &mut Image, number: u64, bytes: &[u8]) -> Result<bool, StoreError> {
    image.observe(&object_key(id(number), 1), bytes)
}

fn reject(image: &Image, owner: u64) {
    assert_eq!(
        image
            .verify(id(owner), &authority::Image::default())
            .unwrap_err()
            .kind,
        StoreErrorKind::Corrupt
    );
}

fn execute(group: &mut MemoryGroup<'_>, source: &str) {
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    install_for_profile(group, 1, &artifact, PROFILE).unwrap();
    let progress = run_delivery(group, 1, source, 500_000).unwrap();
    assert!(
        matches!(progress, DeliveryProgress::Quiescent { .. }),
        "{progress:?}"
    );
}

fn guest_value(group: &mut MemoryGroup<'_>, global: ObjectId, name: &str) -> Value {
    Heap::new(group)
        .get_property(global, &name.encode_utf16().collect::<Vec<_>>())
        .unwrap()
}

fn guest_object(group: &mut MemoryGroup<'_>, global: ObjectId, name: &str) -> ObjectId {
    let Value::Object(id) = guest_value(group, global, name) else {
        panic!("expected object at {name}");
    };
    id
}

fn joins(group: &MemoryGroup<'_>) -> BTreeMap<Key, Joined> {
    let reader = group.finalization_inventory().unwrap();
    let grant = Budget {
        record_operations: 64,
        logical_bytes: 1 << 20,
    };
    let mut image = Image::default();
    let mut authority = authority::Image::default();
    let mut after = None;
    loop {
        match reader.next_point(after.as_ref(), grant).outcome.unwrap() {
            InventoryResult::Point { cursor, value } => {
                authority.observe(cursor.key(), &value).unwrap();
                image.observe(cursor.key(), &value).unwrap();
                after = Some(cursor);
            }
            InventoryResult::Exhausted => break,
            InventoryResult::Deferred => panic!("guest inventory deferred"),
        }
    }

    let mut after = None;
    let mut results = BTreeMap::new();
    while let Some(key) = image.next_key(after) {
        assert!(after.is_none_or(|old| old < key));
        results.insert(key, image.verify(key, &authority).unwrap());
        after = Some(key);
    }
    results
}

#[test]
fn native_nested_proxy_keeps_revoked_kind_and_revoker_keeps_ordinary_shape() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_finalization_cells_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: 71,
        }],
    )
    .unwrap();
    execute(
        &mut group,
        r#"
        globalThis.target = function () {};
        globalThis.handler = { get() { throw 'unexpected getter trap'; } };
        const pair = Proxy.revocable(target, handler);
        globalThis.inner = pair.proxy;
        globalThis.revoke = pair.revoke;
        globalThis.outer = new Proxy(inner, handler);
        globalThis.byteProxy = new Proxy(out, handler);
        globalThis.intrinsicProxy = new Proxy(Map, handler);
        globalThis.compartmentProxy = new Proxy(Compartment, handler);
        const weak = new WeakMap();
        weak.set(inner, handler);
        const registry = new FinalizationRegistry(() => {});
        registry.register(inner, undefined, outer);
        delete revoke.name;
        revoke.payload = handler;
        Object.setPrototypeOf(revoke, null);
    "#,
    );
    let global = compartment_global(&mut group, 1).unwrap().unwrap();
    let target = guest_object(&mut group, global, "target");
    let handler = guest_object(&mut group, global, "handler");
    let inner = guest_object(&mut group, global, "inner");
    let outer = guest_object(&mut group, global, "outer");
    let revoke = guest_object(&mut group, global, "revoke");
    let byte_proxy = guest_object(&mut group, global, "byteProxy");
    let intrinsic_proxy = guest_object(&mut group, global, "intrinsicProxy");
    let compartment_proxy = guest_object(&mut group, global, "compartmentProxy");
    let compartment = guest_object(&mut group, global, "Compartment");
    let Value::Native(Native::ByteOut {
        identity: endowment,
        tag,
    }) = guest_value(&mut group, global, "out")
    else {
        panic!("expected ByteOut");
    };

    let before = joins(&group);
    for (owner, kind, target) in [
        (inner, ProxyKind::Constructor, LocalNode::Object(target)),
        (outer, ProxyKind::Constructor, LocalNode::Object(inner)),
        (
            byte_proxy,
            ProxyKind::Callable,
            LocalNode::ByteOut {
                authority: endowment,
                operation: tag,
            },
        ),
        (
            intrinsic_proxy,
            ProxyKind::Constructor,
            LocalNode::Intrinsic("Map"),
        ),
        (
            compartment_proxy,
            ProxyKind::Constructor,
            LocalNode::Object(compartment),
        ),
    ] {
        assert_eq!(
            before[&owner],
            Joined::Proxy {
                owner,
                kind,
                links: Some((target, LocalNode::Object(handler))),
            }
        );
        assert_eq!(
            before[&owner].edges().collect::<Vec<_>>(),
            [
                (LocalNode::Object(owner), target),
                (LocalNode::Object(owner), LocalNode::Object(handler)),
            ]
        );
    }
    assert_eq!(
        before[&revoke],
        Joined::Revoker {
            owner: revoke,
            proxy: Some(inner)
        }
    );
    assert_eq!(
        before[&revoke].edges().collect::<Vec<_>>(),
        [(LocalNode::Object(revoke), LocalNode::Object(inner))]
    );

    execute(&mut group, "revoke();");
    let after = joins(&group);
    assert_eq!(
        after[&inner],
        Joined::Proxy {
            owner: inner,
            kind: ProxyKind::Constructor,
            links: None
        }
    );
    assert_eq!(
        after[&revoke],
        Joined::Revoker {
            owner: revoke,
            proxy: None
        }
    );
    assert!(after[&inner].edges().next().is_none());
    assert!(after[&revoke].edges().next().is_none());
    assert_eq!(after[&outer], before[&outer]);
}

#[test]
fn live_links_reject_wrong_target_role_private_or_unissued_endpoints() {
    let mut image = Image::default();
    frontier(&mut image, 20);
    header(&mut image, 1, &[1]).unwrap();
    header(&mut image, 2, &[4]).unwrap();
    header(&mut image, 3, &[crate::heap::derived::DERIVED_SCOPE_TAG]).unwrap();
    header(&mut image, 4, &[async_from_sync::OBJECT_TAG]).unwrap();
    header(&mut image, 21, &[1]).unwrap();
    for (owner, kind, target, handler) in [
        (5, ProxyKind::Callable, heap_ref(1), heap_ref(1)),
        (6, ProxyKind::Constructor, heap_ref(2), heap_ref(1)),
        (7, ProxyKind::NonCallable, heap_ref(3), heap_ref(1)),
        (8, ProxyKind::Callable, heap_ref(2), heap_ref(4)),
        (9, ProxyKind::Callable, heap_ref(2), heap_ref(21)),
        (10, ProxyKind::Callable, heap_ref(2), heap_ref(19)),
        (
            11,
            ProxyKind::Callable,
            ObjectReference::ByteOut {
                identity: id(2).nonzero().unwrap(),
                tag: 7,
            },
            heap_ref(1),
        ),
        (22, ProxyKind::NonCallable, heap_ref(1), heap_ref(1)),
    ] {
        header(&mut image, owner, &live(kind, target, handler)).unwrap();
        reject(&image, owner);
    }
    header(
        &mut image,
        12,
        &live(ProxyKind::Callable, heap_ref(2), heap_ref(1)),
    )
    .unwrap();
    assert!(image.verify(id(12), &authority::Image::default()).is_ok());
}

#[test]
fn active_revoker_requires_unique_live_proxy_and_exclusive_companions() {
    let mut image = Image::default();
    frontier(&mut image, 20);
    header(&mut image, 1, &[1]).unwrap();
    header(
        &mut image,
        2,
        &live(ProxyKind::NonCallable, heap_ref(1), heap_ref(1)),
    )
    .unwrap();
    header(&mut image, 3, &revoked(ProxyKind::NonCallable)).unwrap();
    header(&mut image, 4, &revoker(2)).unwrap();
    assert_eq!(
        header(&mut image, 5, &revoker(2)).unwrap_err().kind,
        StoreErrorKind::Corrupt
    );
    assert_eq!(image.next_key(Some(id(4))), None);
    assert_eq!(
        image.verify(id(4), &authority::Image::default()).unwrap(),
        Joined::Revoker {
            owner: id(4),
            proxy: Some(id(2))
        }
    );
    for (owner, target) in [(5, 3), (6, 1), (7, 15)] {
        header(&mut image, owner, &revoker(target)).unwrap();
        reject(&image, owner);
    }

    image
        .observe(&property_key(id(2), &[u16::from(b'x')]), &[0])
        .unwrap();
    reject(&image, 2);
    reject(&image, 4);
    header(
        &mut image,
        8,
        &bytes(ProxyRecord::Revoker(RevokerSlot::Inactive)),
    )
    .unwrap();
    image.observe(&crate::vm::closure_key(id(8)), &[]).unwrap();
    reject(&image, 8);
}

#[test]
fn revoker_property_extent_must_match_present_descriptors() {
    let mut image = Image::default();
    frontier(&mut image, 10);
    header(
        &mut image,
        1,
        &bytes(ProxyRecord::Revoker(RevokerSlot::Inactive)),
    )
    .unwrap();
    assert!(image.verify(id(1), &authority::Image::default()).is_ok());
    image
        .observe(&property_key(id(1), &[u16::from(b'x')]), &[0])
        .unwrap();
    reject(&image, 1);
}
