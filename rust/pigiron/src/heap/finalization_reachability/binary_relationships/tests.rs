use super::*;
use crate::{
    heap::{object_key, Heap, Value},
    program_wire::{compile_artifact_for_profile, install_for_profile},
    store::{
        finalization_inventory::{Budget, FinalizationInventorySource, InventoryResult},
        memory::MemoryGroup,
        MemoryStore, Store, StoreErrorKind,
    },
    vm::{
        compartment_global, create_finalization_cells_compartment, run_delivery, DeliveryProgress,
    },
};

use super::super::PROFILE;

fn object(id: u64) -> ObjectId {
    ObjectId::read(&id.to_be_bytes()).unwrap()
}

fn page_key(owner: ObjectId, page: u32) -> PointKey {
    let mut key = object_key(owner, PAGE_TAG);
    key.key.extend(page.to_be_bytes());
    key
}

fn header(image: &mut Image, owner: ObjectId, role: Object) -> Result<bool, StoreError> {
    image.observe(&object_key(owner, 1), &role.encode())
}

fn execute(group: &mut MemoryGroup<'_>, source: &str) {
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    install_for_profile(group, 1, &artifact, PROFILE).unwrap();
    let progress = run_delivery(group, 1, source, 300_000).unwrap();
    assert!(
        matches!(progress, DeliveryProgress::Quiescent { .. }),
        "{progress:?}"
    );
}

fn guest_object(group: &mut MemoryGroup<'_>, global: ObjectId, name: &str) -> ObjectId {
    let Value::Object(id) = Heap::new(group)
        .get_property(global, &name.encode_utf16().collect::<Vec<_>>())
        .unwrap()
    else {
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
    let mut after = None;
    loop {
        match reader.next_point(after.as_ref(), grant).outcome.unwrap() {
            InventoryResult::Point { cursor, value } => {
                image.observe(cursor.key(), &value).unwrap();
                after = Some(cursor);
            }
            InventoryResult::Exhausted => break,
            InventoryResult::Deferred => panic!("guest inventory deferred"),
        }
    }
    let mut results = BTreeMap::new();
    let mut after = None;
    while let Some(key) = image.next_key(after) {
        assert!(after.is_none_or(|old| old < key));
        results.insert(key, image.verify(key).unwrap());
        after = Some(key);
    }
    results
}

#[test]
fn guest_sparse_buffer_preserves_all_present_pages_outside_alias_spans() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_finalization_cells_compartment(&mut group, 1, &[]).unwrap();
    execute(
        &mut group,
        r#"
        globalThis.buffer = new ArrayBuffer(12291);
        globalThis.full = new Uint8Array(buffer);
        full[0] = 17;
        full[12290] = 31;
        globalThis.alias = new Uint8Array(buffer, 4096, 3);
        globalThis.empty = new Uint8Array(buffer, 12291, 0);
    "#,
    );
    let global = compartment_global(&mut group, 1).unwrap().unwrap();
    let buffer = guest_object(&mut group, global, "buffer");
    let full = guest_object(&mut group, global, "full");
    let alias = guest_object(&mut group, global, "alias");
    let empty = guest_object(&mut group, global, "empty");
    let before = joins(&group);
    assert_eq!(
        before[&Key::Header(buffer)],
        Joined::Buffer {
            owner: buffer,
            length: 12291
        }
    );
    for owner in [full, alias, empty] {
        assert_eq!(before[&Key::Header(owner)], Joined::View { owner, buffer });
    }
    let pages: Vec<_> = before
        .values()
        .filter_map(|row| match row {
            Joined::Page {
                buffer: owner,
                number,
            } if *owner == buffer => Some(*number),
            _ => None,
        })
        .collect();
    assert_eq!(pages, [0, 3]);

    execute(&mut group, "full[0] = 0;");
    let after = joins(&group);
    assert!(!after.contains_key(&Key::Page(buffer, 0)));
    assert_eq!(
        after[&Key::Page(buffer, 3)],
        Joined::Page { buffer, number: 3 }
    );
    assert_eq!(
        after[&Key::Header(alias)],
        Joined::View {
            owner: alias,
            buffer
        }
    );
}

#[test]
fn sparse_native_extent_does_not_expand_implied_pages() {
    let mut image = Image::default();
    let buffer = object(1);
    let end_view = object(2);
    let last = u32::MAX / PAGE_BYTES;

    // A stored zero page and nonzero final-page padding are accepted by the
    // runtime. Neither changes sparse, logical byte ownership.
    image
        .observe(&page_key(buffer, 0), &[0; PAGE_BYTES as usize])
        .unwrap();
    let mut final_page = [0; PAGE_BYTES as usize];
    final_page[PAGE_BYTES as usize - 1] = 3;
    image.observe(&page_key(buffer, last), &final_page).unwrap();
    header(&mut image, buffer, Object::ArrayBuffer(u32::MAX)).unwrap();
    header(
        &mut image,
        end_view,
        Object::Uint8Array(Uint8View {
            buffer,
            offset: u32::MAX,
            length: 0,
        }),
    )
    .unwrap();

    let mut after = None;
    for key in [
        Key::Header(buffer),
        Key::Header(end_view),
        Key::Page(buffer, 0),
        Key::Page(buffer, last),
    ] {
        assert_eq!(image.next_key(after), Some(key));
        image.verify(key).unwrap();
        after = Some(key);
    }
    assert_eq!(image.next_key(after), None);
}

fn corrupt_key(image: &Image, key: Key) {
    assert_eq!(image.verify(key).unwrap_err().kind, StoreErrorKind::Corrupt);
}

#[test]
fn orphan_pages_and_wrong_kind_or_out_of_range_views_fail_closed() {
    let buffer = object(1);
    let ordinary = object(2);
    let good = object(3);
    let over = object(4);
    let wrong = object(5);
    let missing = object(6);
    let mut image = Image::default();
    header(&mut image, buffer, Object::ArrayBuffer(PAGE_BYTES)).unwrap();
    assert!(!header(&mut image, ordinary, Object::Ordinary).unwrap());
    for (owner, target, offset, length) in [
        (good, buffer, PAGE_BYTES - 1, 1),
        (over, buffer, PAGE_BYTES, 1),
        (wrong, ordinary, 0, 1),
        (missing, object(100), 0, 0),
    ] {
        header(
            &mut image,
            owner,
            Object::Uint8Array(Uint8View {
                buffer: target,
                offset,
                length,
            }),
        )
        .unwrap();
    }
    for (owner, number) in [(buffer, 1), (ordinary, 0), (missing, 0), (object(101), 0)] {
        image
            .observe(&page_key(owner, number), &[1; PAGE_BYTES as usize])
            .unwrap();
        corrupt_key(&image, Key::Page(owner, number));
    }
    for owner in [over, wrong, missing] {
        corrupt_key(&image, Key::Header(owner));
    }
    assert_eq!(
        image.verify(Key::Header(good)).unwrap(),
        Joined::View {
            owner: good,
            buffer
        }
    );
    assert!(header(&mut image, buffer, Object::ArrayBuffer(0)).is_err());
    assert_eq!(
        image.verify(Key::Header(good)).unwrap(),
        Joined::View {
            owner: good,
            buffer
        }
    );

    let zero = object(7);
    header(&mut image, zero, Object::ArrayBuffer(0)).unwrap();
    image
        .observe(&page_key(zero, 0), &[0; PAGE_BYTES as usize])
        .unwrap();
    corrupt_key(&image, Key::Page(zero, 0));
}

#[test]
fn decoder_rejects_malformed_widths_and_ranges_before_indexing() {
    let owner = object(1);
    let mut image = Image::default();
    let overflow = Object::Uint8Array(Uint8View {
        buffer: owner,
        offset: u32::MAX,
        length: 1,
    })
    .encode();
    for (key, bytes) in [
        (object_key(owner, 1), vec![6, 0]),
        (object_key(owner, 1), overflow),
        (object_key(owner, PAGE_TAG), vec![0; PAGE_BYTES as usize]),
        (page_key(owner, 0), vec![0; PAGE_BYTES as usize - 1]),
        (
            page_key(owner, u32::MAX / PAGE_BYTES + 1),
            vec![0; PAGE_BYTES as usize],
        ),
    ] {
        assert_eq!(
            image.observe(&key, &bytes).unwrap_err().kind,
            StoreErrorKind::Corrupt,
            "{key:?}"
        );
    }
    let mut opaque = page_key(owner, 0);
    opaque.space = Space::Code;
    assert!(!image.observe(&opaque, &[]).unwrap());
    assert_eq!(image.next_key(None), None);
}
