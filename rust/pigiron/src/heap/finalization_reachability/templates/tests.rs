use std::collections::BTreeMap;

use crate::{
    compiler::{ScriptProfile, ScriptProgram},
    heap::{
        finalization_reachability::PROFILE, object_key, property::PROTOTYPE_PREFIX, property_key,
        template_literals::site_key,
    },
    program_wire::{compile_artifact_for_profile, install_for_profile, load_for_profile},
    store::{
        finalization_inventory::{Budget, FinalizationInventorySource, InventoryResult},
        MemoryStore, Store, StoreErrorKind,
    },
    vm::{create_finalization_cells_compartment, run_delivery, DeliveryProgress},
};

use super::*;

type Rows = BTreeMap<PointKey, Vec<u8>>;

fn guest_rows() -> Rows {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_finalization_cells_compartment(&mut group, 0, &[]).unwrap();
    let script = r#"
        function tag(value) { return value; }
        tag`first${1}last`;
        function call() { return tag`bad\xZ`; }
        call();
        call();
        const ordinary = {};
        const array = [9];
        const weak = new WeakMap();
        weak.set(ordinary, array);
    "#;
    let artifact = compile_artifact_for_profile(script, PROFILE).unwrap();
    install_for_profile(&mut group, 0, &artifact, PROFILE).unwrap();
    let outcome = run_delivery(&mut group, 0, script, 180_000).unwrap();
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
    let mut rows = Rows::new();
    loop {
        match inventory
            .next_point(after.as_ref(), allowance)
            .outcome
            .unwrap()
        {
            InventoryResult::Point { cursor, value } => {
                assert!(rows.insert(cursor.key().clone(), value).is_none());
                after = Some(cursor);
            }
            InventoryResult::Exhausted => return rows,
            InventoryResult::Deferred => panic!("fixture must fit the inventory allowance"),
        }
    }
}

fn observe(rows: &Rows) -> Result<Image, StoreError> {
    let mut image = Image::default();
    for (key, body) in rows {
        image.observe(key, body)?;
    }
    Ok(image)
}

fn artifact(rows: &Rows, key: Key) -> ScriptProgram {
    let code = rows
        .get(&PointKey {
            space: Space::Code,
            key: key.artifact().to_vec(),
        })
        .unwrap();
    load_for_profile(code, PROFILE).unwrap()
}

fn verify(
    image: &mut Image,
    rows: &Rows,
    key: Key,
    code: &ScriptProgram,
) -> Result<Joined, StoreError> {
    let mut reads = 0;
    let result = image.verify(key, code, |point, max| {
        reads += 1;
        assert!(image_probe_shape(point), "{point:?}");
        Ok(rows.get(point).filter(|body| body.len() <= max).cloned())
    });
    let limit = if key.segment.is_some() { 8 } else { 13 };
    assert!(reads <= limit, "excess point reads: {reads}");
    result
}

// Every joined verifier lookup terminates at an Array header, fixed metadata,
// or the exact runtime property and companion addresses.
fn image_probe_shape(key: &PointKey) -> bool {
    key.space == Space::Heap && matches!(key.key.first(), Some(1 | 2 | 9 | 10 | 11 | 12 | 13 | 22))
}

fn run_joins(rows: &Rows) -> Result<Vec<(Key, ObjectId, ObjectId)>, StoreError> {
    let mut image = observe(rows)?;
    let mut finished = Vec::new();
    let mut after = None;
    while let Some(key) = image.next_key(after) {
        assert!(after.is_none_or(|previous| previous < key));
        let code = artifact(rows, key);
        if let Joined::Site {
            artifact,
            cooked,
            raw,
        } = verify(&mut image, rows, key, &code)?
        {
            assert_eq!(artifact, key.artifact());
            assert_ne!(cooked, raw);
            finished.push((key, cooked, raw));
        }
        after = Some(key);
    }
    Ok(finished)
}

#[test]
fn guest_cache_verifies_script_and_function_sites_through_exact_segment_steps() {
    let rows = guest_rows();
    let mut image = observe(&rows).unwrap();
    let first = image.next_key(None).unwrap();
    assert_eq!(first.site.function, 0);
    let code = artifact(&rows, first);
    let second_segment = Key {
        site: first.site,
        segment: Some(1),
    };
    assert!(verify(&mut image, &rows, second_segment, &code).is_err());
    assert_eq!(
        verify(&mut image, &rows, first, &code).unwrap(),
        Joined::More
    );
    assert!(verify(&mut image, &rows, second_segment, &code).is_err());

    let joined = run_joins(&rows).unwrap();
    assert_eq!(joined.len(), 2);
    assert_eq!(joined[0].0.segment, Some(1));
    assert_eq!(joined[1].0.segment, Some(0));
    assert_ne!(joined[1].0.site.function, 0);
    assert_ne!(joined[0].1, joined[1].1);
    assert_ne!(joined[0].2, joined[1].2);
    // Weak, finalization and collection suffixes are unrelated to
    // the frozen Arrays even if their address payloads share an ID.
    let mut extra = rows.clone();
    for &(_, cooked, raw) in &joined {
        for tag in [
            crate::heap::weak::MAP_MEMBERSHIP,
            crate::heap::indexed_map::MASK_PREFIX,
            crate::heap::finalization_cells::ACTIVE_CELL,
        ] {
            extra.insert(object_key(raw, tag), vec![0]);
            extra.insert(object_key(cooked, tag), vec![0]);
        }
    }
    assert_eq!(run_joins(&extra).unwrap(), joined);
}

#[test]
fn mismatched_code_array_descriptors_and_shared_array_claims_are_rejected() {
    let rows = guest_rows();
    let finished = run_joins(&rows).unwrap();
    let (first, cooked, raw) = finished[0];
    let mut bad_code = observe(&rows).unwrap();
    let foreign =
        compile_artifact_for_profile("0;", ScriptProfile::FinalizationRegistry68).unwrap();
    let foreign = load_for_profile(foreign.bytes(), PROFILE).unwrap();
    let first_step = Key {
        site: first.site,
        segment: None,
    };
    assert_eq!(
        verify(&mut bad_code, &rows, first_step, &foreign)
            .unwrap_err()
            .kind,
        StoreErrorKind::Corrupt
    );

    let mut extra = rows.clone();
    extra.insert(object_key(raw, PROTOTYPE_PREFIX), vec![1]);
    assert_eq!(run_joins(&extra).unwrap_err().kind, StoreErrorKind::Corrupt);

    let mut bad_data = rows.clone();
    let key = property_key(raw, &[b'0' as u16]);
    let record = bad_data.get_mut(&key).unwrap();
    let last = record.last_mut().unwrap();
    *last ^= 1;
    assert_eq!(
        run_joins(&bad_data).unwrap_err().kind,
        StoreErrorKind::Corrupt
    );

    let mut shared = rows.clone();
    let other = finished[1].0.site;
    shared.insert(
        site_key(&other.artifact, other.function, other.offset),
        cooked.to_bytes().to_vec(),
    );
    assert_eq!(
        run_joins(&shared).unwrap_err().kind,
        StoreErrorKind::Corrupt
    );

    let mut bad_offset = rows;
    let address = site_key(&first.site.artifact, first.site.function, first.site.offset);
    let body = bad_offset.remove(&address).unwrap();
    bad_offset.insert(
        site_key(&first.site.artifact, first.site.function, u32::MAX),
        body,
    );
    assert_eq!(
        run_joins(&bad_offset).unwrap_err().kind,
        StoreErrorKind::Corrupt
    );
}

#[test]
fn site_decoder_rejects_bad_namespace_address_and_identity() {
    let mut key = site_key(&[3; 32], 0, 0);
    let id = 1u64.to_be_bytes();
    assert!(decode_point(&key, &id).unwrap().is_some());
    assert_eq!(
        decode_point(&key, &[0; 8]).err().unwrap().kind,
        StoreErrorKind::Corrupt
    );
    assert_eq!(
        decode_point(&key, &[0; 7]).err().unwrap().kind,
        StoreErrorKind::Corrupt
    );
    key.space = Space::Heap;
    assert_eq!(
        decode_point(&key, &id).err().unwrap().kind,
        StoreErrorKind::Corrupt
    );
    key.space = Space::Execution;
    key.key.push(0);
    assert_eq!(
        decode_point(&key, &id).err().unwrap().kind,
        StoreErrorKind::Corrupt
    );
}
