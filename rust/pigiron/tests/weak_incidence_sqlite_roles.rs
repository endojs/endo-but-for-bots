//! Direct role proofs against a pinned, committed layout-4 SQLite view.
#![forbid(unsafe_code)]
#![cfg(all(
    feature = "native-sqlite",
    feature = "gc-queries",
    not(target_arch = "wasm32")
))]

use pigiron::{
    sqlite::{
        weak_incidence_pin::{
            Binding, Budget, PinError, PinProgress, SnapshotId, SourcePin, WeakPointProgress,
            WeakPrefix, Work,
        },
        InventoryWork, SqliteStore,
    },
    store::{Change, NextHead, PointKey, Publication, Space, StoreGroup, WEAK_COLLECTIONS_FORMAT},
};
use rusqlite::{params, Connection};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const BINDING: Binding = Binding {
    source: SnapshotId([1; 32]),
    scratch: SnapshotId([2; 32]),
};
const FULL: Budget = Budget {
    record_operations: 64,
    logical_bytes: 1_048_576,
};

fn point(db: &Connection, space: Space, key: &[u8], value: &[u8]) {
    let sql = match (space, key[0]) {
        (Space::Heap, 0x1c | 0x1e) => {
            "INSERT OR REPLACE INTO pigiron_weak_membership VALUES (?1, ?2, ?3)"
        }
        (Space::Heap, 0x1d) => "INSERT OR REPLACE INTO pigiron_weak_value VALUES (?1, ?2, ?3)",
        _ => "INSERT OR REPLACE INTO pigiron_record VALUES (?1, ?2, ?3)",
    };
    db.prepare_cached(sql)
        .unwrap()
        .execute(params![space as u8, key, value])
        .unwrap();
}

fn field(prefix: &[u8], id: u64) -> Vec<u8> {
    [prefix, &id.to_be_bytes()].concat()
}

fn header(db: &Connection, id: u64, bytes: &[u8]) {
    point(db, Space::Heap, &field(&[1], id), bytes);
}

fn address(prefix: u8, owner: u64, suffix: &[u8]) -> Vec<u8> {
    [&[prefix][..], &owner.to_be_bytes(), suffix].concat()
}

fn map_pair(db: &Connection, suffix: &[u8], payload: &[u8]) {
    point(
        db,
        Space::Heap,
        &address(0x1c, 1, suffix),
        &u32::try_from(payload.len()).unwrap().to_be_bytes(),
    );
    point(db, Space::Heap, &address(0x1d, 1, suffix), payload);
}

// Publish the exact tuple using the ordinary writer, then install point-level
// fixtures without weakening SQLite's partition or schema constraints.
fn with_pin<T>(seed: impl FnOnce(&Connection), read: impl FnOnce(&SourcePin<'_>) -> T) -> T {
    let fixture = cold::Fixture::new();
    let store = SqliteStore::open_weak_collections(fixture.path()).unwrap();
    let mut group = store.begin(None).unwrap();
    group.enable_weak_collections_format().unwrap();
    group
        .stage_group(&[Change::Put(
            PointKey {
                space: Space::Allocation,
                key: b"object".to_vec(),
            },
            8_u64.to_be_bytes().to_vec(),
        )])
        .unwrap();
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "weak-role-proof".into(),
                format_version: WEAK_COLLECTIONS_FORMAT.into(),
                consumer: vec![],
            },
            &[],
        ),
        Publication::Committed(_)
    ));
    {
        let mut writer = Connection::open(fixture.path()).unwrap();
        let transaction = writer.transaction().unwrap();
        header(&transaction, 1, &[0x25]);
        header(&transaction, 2, &[0x26]);
        header(&transaction, 3, &[1]);
        seed(&transaction);
        transaction.commit().unwrap();
    }
    let mut pin = SourcePin::new(&store, BINDING, store.snapshot().unwrap().unwrap());
    assert_eq!(pin.establish_pin(BINDING, FULL).0, Ok(PinProgress::Pinned));
    read(&pin)
}

fn verified(
    pin: &SourcePin<'_>,
    prefix: WeakPrefix,
) -> (Result<WeakPointProgress, PinError>, Work) {
    pin.next_verified_weak_point(BINDING, prefix, None, FULL)
}

fn assert_point(progress: Result<WeakPointProgress, PinError>, key: &[u8], value: Option<&[u8]>) {
    let WeakPointProgress::Point(point) = progress.unwrap() else {
        panic!("expected verified point {key:?}");
    };
    assert_eq!(point.key, key);
    assert_eq!(point.map_value.as_deref(), value);
}

#[test]
fn rejects_bad_owner_frame_and_unissued_or_malformed_object_roles() {
    let key = field(&[6], 3);
    for fault in [
        "wrong-owner",
        "absent-owner",
        "set-frame",
        "unissued-key",
        "unissued-value",
        "missing-value-header",
        "malformed-key-header",
        "oversized-key-header",
        "bad-counter-width",
    ] {
        with_pin(
            |db| match fault {
                "wrong-owner" => {
                    map_pair(db, &key, &[0]);
                    header(db, 1, &[0x26]);
                }
                "absent-owner" => {
                    map_pair(db, &key, &[0]);
                    db.execute(
                        "DELETE FROM pigiron_record WHERE space = 1 AND key = ?1",
                        [field(&[1], 1)],
                    )
                    .unwrap();
                }
                "set-frame" => {
                    point(db, Space::Heap, &address(0x1e, 2, &key), &[1, 0]);
                }
                "unissued-key" => {
                    header(db, 9, &[1]);
                    map_pair(db, &field(&[6], 9), &[0]);
                }
                "unissued-value" => {
                    header(db, 9, &[1]);
                    map_pair(db, &key, &field(&[6], 9));
                }
                "missing-value-header" => map_pair(db, &key, &field(&[6], 8)),
                "malformed-key-header" => {
                    map_pair(db, &key, &[0]);
                    header(db, 3, &[1, 0]);
                }
                "oversized-key-header" => {
                    map_pair(db, &key, &[0]);
                    header(db, 3, &vec![0x01; 131_073]);
                }
                "bad-counter-width" => {
                    map_pair(db, &key, &[0]);
                    point(db, Space::Allocation, b"object", &[0, 8]);
                    // Bypass the RegExp allocation journal for this injected
                    // fault so the role verifier can inspect the counter.
                    db.execute("DELETE FROM pigiron_regexp_dirty WHERE kind = 3", [])
                        .unwrap();
                }
                _ => unreachable!(),
            },
            |pin| {
                let prefix = if fault == "set-frame" {
                    WeakPrefix::SetMembership
                } else {
                    WeakPrefix::MapMembership
                };
                let (result, work) = verified(pin, prefix);
                assert_eq!(result, Err(PinError::Corrupt), "{fault}");
                assert!(work.logical_bytes < 1024, "{fault}: {work:?}");
                if [
                    "wrong-owner",
                    "absent-owner",
                    "unissued-key",
                    "malformed-key-header",
                ]
                .contains(&fault)
                {
                    assert_eq!(
                        verified(pin, WeakPrefix::MapValue).0,
                        Err(PinError::Corrupt),
                        "{fault} in reverse pass"
                    );
                }
            },
        );
    }
}

fn symbol(db: &Connection, kind: u8, count: u32, text: Option<&[u8]>) {
    point(
        db,
        Space::Allocation,
        b"script-symbol",
        &2_u64.to_be_bytes(),
    );
    point(
        db,
        Space::Execution,
        &field(b"script-symbol-meta/", 2),
        [&[kind][..], &count.to_be_bytes()].concat().as_slice(),
    );
    if let Some(text) = text {
        point(
            db,
            Space::Execution,
            &field(b"script-symbol-text/", 2),
            text,
        );
    }
}

#[test]
fn dynamic_symbol_key_checks_absent_and_empty_text_separately() {
    let suffix = field(&[0x0c], 2);
    let key = address(0x1e, 2, &suffix);
    for (kind, count, text, valid) in [
        (0, 0, None, true),
        (0, 0, Some(&[][..]), false),
        (1, 0, Some(&[][..]), true),
        (1, 0, None, false),
        (1, 1, Some(&[0, 1, 0][..]), false),
    ] {
        with_pin(
            |db| {
                symbol(db, kind, count, text);
                point(db, Space::Heap, &key, &[1]);
            },
            |pin| {
                let (progress, work) = verified(pin, WeakPrefix::SetMembership);
                if valid {
                    assert_point(progress, &key, None);
                } else {
                    assert_eq!(progress, Err(PinError::Corrupt), "{kind} {count} {text:?}");
                }
                assert!(work.logical_bytes < 1024, "{work:?}");
            },
        );
    }
}

#[test]
fn registered_symbol_requires_exact_registry_provenance_and_is_never_a_weak_key() {
    let symbol = field(&[0x0c], 2);
    let object = field(&[6], 3);
    // Deliberately use a lone surrogate. The registry key uses its original
    // UTF-16BE code unit, without converting it into Unicode scalar values.
    let text = [0xd8, 0x00];
    for (registry, valid) in [
        (None, false),
        (Some(3_u64.to_be_bytes()), false),
        (Some(2_u64.to_be_bytes()), true),
    ] {
        with_pin(
            |db| {
                self::symbol(db, 2, 1, Some(&text));
                if let Some(value) = registry {
                    point(
                        db,
                        Space::Execution,
                        &[b"script-symbol-registry/".as_slice(), &text].concat(),
                        &value,
                    );
                }
                map_pair(db, &object, &symbol);
                point(db, Space::Heap, &address(0x1e, 2, &symbol), &[1]);
            },
            |pin| {
                let forward = verified(pin, WeakPrefix::MapMembership).0;
                if valid {
                    assert_point(forward, &address(0x1c, 1, &object), Some(&symbol));
                } else {
                    assert_eq!(forward, Err(PinError::Corrupt));
                }
                assert_eq!(
                    verified(pin, WeakPrefix::SetMembership).0,
                    Err(PinError::Corrupt)
                );
            },
        );
    }
}

#[test]
fn compact_map_is_a_value_spelling_but_not_a_weak_address_spelling() {
    let object = field(&[6], 3);
    let compact_map = [7, 1];
    let named_map = b"\x07\x11Map";
    with_pin(
        |db| {
            map_pair(db, &object, &compact_map);
            point(db, Space::Heap, &address(0x1e, 2, named_map), &[1]);
        },
        |pin| {
            assert_point(
                verified(pin, WeakPrefix::MapMembership).0,
                &address(0x1c, 1, &object),
                Some(&compact_map),
            );
            assert_point(
                verified(pin, WeakPrefix::SetMembership).0,
                &address(0x1e, 2, named_map),
                None,
            );
        },
    );
    with_pin(
        |db| map_pair(db, &compact_map, &[0]),
        |pin| {
            assert_eq!(
                verified(pin, WeakPrefix::MapMembership).0,
                Err(PinError::Corrupt)
            );
        },
    );
}

fn authority(identity: u64, tag: u32) -> Vec<u8> {
    [&identity.to_be_bytes()[..], &tag.to_be_bytes()].concat()
}

fn install_byte_out(db: &Connection, identity: u64, tag: u32, home: u64, global: u64) {
    point(
        db,
        Space::Execution,
        &[
            b"script-endowment-home/".as_slice(),
            &authority(identity, tag),
        ]
        .concat(),
        &home.to_be_bytes(),
    );
    point(
        db,
        Space::Root,
        &field(b"script-global/", home),
        &global.to_be_bytes(),
    );
}

#[test]
fn byte_out_requires_its_exact_tag_issued_function_and_issued_ordinary_global() {
    let suffix = [&[7, 8][..], &authority(4, 19)].concat();
    for (fault, valid) in [
        ("none", true),
        ("tag", false),
        ("function-brand", false),
        ("function-width", false),
        ("function-unissued", false),
        ("global-brand", false),
        ("global-width", false),
        ("global-unissued", false),
        ("missing-global", false),
    ] {
        with_pin(
            |db| {
                let identity = if fault == "function-unissued" { 9 } else { 4 };
                let suffix = [&[7, 8][..], &authority(identity, 19)].concat();
                map_pair(db, &field(&[6], 3), &suffix);
                point(db, Space::Heap, &address(0x1e, 2, &suffix), &[1]);
                let function: &[u8] = match fault {
                    "function-brand" => &[1],
                    "function-width" => &[4, 0],
                    _ => &[4],
                };
                header(db, identity, function);
                let global = if fault == "global-unissued" { 10 } else { 5 };
                let global_header: &[u8] = match fault {
                    "global-brand" => &[4],
                    "global-width" => &[1, 0],
                    _ => &[1],
                };
                header(db, global, global_header);
                // A matching identity at another tag never supplies authority.
                install_byte_out(db, identity, 18, 1, 6);
                header(db, 6, &[1]);
                if fault != "tag" {
                    install_byte_out(db, identity, 19, 0, global);
                }
                if fault == "missing-global" {
                    db.execute(
                        "DELETE FROM pigiron_record WHERE space = 0 AND key = ?1",
                        [field(b"script-global/", 0)],
                    )
                    .unwrap();
                }
            },
            |pin| {
                let set = verified(pin, WeakPrefix::SetMembership).0;
                let map = verified(pin, WeakPrefix::MapMembership).0;
                if valid {
                    assert_point(set, &address(0x1e, 2, &suffix), None);
                    assert_point(map, &address(0x1c, 1, &field(&[6], 3)), Some(&suffix));
                } else {
                    assert_eq!(set, Err(PinError::Corrupt), "{fault} as key");
                    assert_eq!(map, Err(PinError::Corrupt), "{fault} as payload");
                }
            },
        );
    }
}

#[test]
fn short_role_grants_defer_and_retry_from_the_same_position() {
    let suffix = field(&[6], 3);
    let payload = field(&[6], 8);
    let prefix = WeakPrefix::MapMembership;
    with_pin(
        |db| {
            header(db, 8, &[1]);
            map_pair(db, &suffix, &payload);
        },
        |pin| {
            let (progress, full) = verified(pin, prefix);
            assert_point(progress, &address(0x1c, 1, &suffix), Some(&payload));
            let syntax_only = pin.next_weak_point(BINDING, prefix, None, FULL).1;
            assert!(syntax_only.record_operations < full.record_operations);
            for grant in [
                Budget {
                    record_operations: syntax_only.record_operations,
                    ..FULL
                },
                Budget {
                    record_operations: full.record_operations - 1,
                    ..FULL
                },
                Budget {
                    logical_bytes: full.logical_bytes - 1,
                    ..FULL
                },
            ] {
                let (progress, used) = pin.next_verified_weak_point(BINDING, prefix, None, grant);
                assert_eq!(progress, Ok(WeakPointProgress::Deferred), "{grant:?}");
                assert!(
                    used.record_operations <= grant.record_operations,
                    "{used:?}"
                );
                assert!(used.logical_bytes <= grant.logical_bytes, "{used:?}");
                let (retried, retry_work) = verified(pin, prefix);
                assert_point(retried, &address(0x1c, 1, &suffix), Some(&payload));
                assert_eq!(retry_work, full);
            }
        },
    );
}

#[test]
fn role_probes_never_scan_unrelated_slots_names_or_registry_points() {
    let suffix = [&[7, 8][..], &authority(4, 19)].concat();
    let payload = field(&[0x0c], 2);
    let measure = |populate| -> InventoryWork {
        with_pin(
            |db| {
                header(db, 4, &[4]);
                install_byte_out(db, 4, 19, 0, 3);
                symbol(db, 2, 1, Some(&[0xd8, 0]));
                point(
                    db,
                    Space::Execution,
                    b"script-symbol-registry/\xd8\x00",
                    &2_u64.to_be_bytes(),
                );
                map_pair(db, &suffix, &payload);
                if populate {
                    for id in 10..10_010 {
                        // Unrelated malformed records are deliberate. They
                        // must not affect the selected direct role predicates.
                        for (space, prefix) in [
                            (Space::Heap, b"\x02".as_slice()),
                            (Space::Root, b"script-global/"),
                            (Space::Execution, b"script-endowment-home/"),
                            (Space::Execution, b"script-promise-combinator-slot/"),
                            (Space::Execution, b"script-symbol-registry/"),
                        ] {
                            point(db, space, &field(prefix, id), &[0xff]);
                        }
                    }
                }
            },
            |pin| {
                let (progress, work) = pin.next_verified_weak_point_measured(
                    BINDING,
                    WeakPrefix::MapMembership,
                    None,
                    FULL,
                );
                assert_point(progress, &address(0x1c, 1, &suffix), Some(&payload));
                assert_eq!(work.fullscan_steps, 0);
                assert_eq!(work.sorts, 0);
                assert_eq!(work.autoindex_rows, 0);
                assert!(work.vm_steps > 0 && work.vm_steps <= 1024, "{work:?}");
                work
            },
        )
    };
    assert_eq!(measure(false), measure(true));
}

#[test]
fn fresh_symbol_text_is_length_only_even_for_a_maximum_width_payload_description() {
    let symbol_id = field(&[0x0c], 2);
    let object = field(&[6], 3);
    let measure = |count| {
        let text = vec![0xd8; 2 * count as usize];
        with_pin(
            |db| {
                symbol(db, 1, count, Some(&text));
                map_pair(db, &object, &symbol_id);
                point(db, Space::Heap, &address(0x1e, 2, &symbol_id), &[1]);
            },
            |pin| {
                let (set, set_work) = verified(pin, WeakPrefix::SetMembership);
                assert_point(set, &address(0x1e, 2, &symbol_id), None);
                let (map, map_work) = verified(pin, WeakPrefix::MapMembership);
                assert_point(map, &address(0x1c, 1, &object), Some(&symbol_id));
                assert!(set_work.logical_bytes < 1024, "{set_work:?}");
                assert!(map_work.logical_bytes < 1024, "{map_work:?}");
                (set_work, map_work)
            },
        )
    };
    assert_eq!(measure(0), measure(65_536));
}

#[test]
fn verified_successor_rejects_missing_or_inconsistent_map_companions() {
    let suffix = field(&[6], 3);
    let key = address(0x1c, 1, &suffix);
    let value = address(0x1d, 1, &suffix);
    for (prefix, frame, payload) in [
        (WeakPrefix::MapMembership, Some([0, 0, 0, 1]), None),
        (WeakPrefix::MapValue, None, Some([0])),
        (WeakPrefix::MapMembership, Some([0, 0, 0, 2]), Some([0])),
    ] {
        with_pin(
            |db| {
                if let Some(frame) = frame {
                    point(db, Space::Heap, &key, &frame);
                }
                if let Some(payload) = payload {
                    point(db, Space::Heap, &value, &payload);
                }
            },
            |pin| assert_eq!(verified(pin, prefix).0, Err(PinError::Corrupt)),
        );
    }
}

#[test]
fn verified_successor_rejects_first_oversized_key_with_a_length_only_grant() {
    with_pin(
        |db| {
            let mut malformed = vec![0; 140];
            malformed[0] = 0x1e;
            point(db, Space::Heap, &malformed, &vec![0; 131_073]);
            point(db, Space::Heap, &address(0x1e, 2, &field(&[6], 3)), &[1]);
        },
        |pin| {
            let (progress, work) = pin.next_verified_weak_point(
                BINDING,
                WeakPrefix::SetMembership,
                None,
                Budget {
                    record_operations: 1,
                    logical_bytes: 64,
                },
            );
            assert_eq!(progress, Err(PinError::Corrupt));
            assert_eq!(work.record_operations, 1);
            assert!(work.logical_bytes < 140);
        },
    );
}

#[test]
fn maximum_registered_text_is_charged_for_transfer_and_registry_key() {
    let text = vec![0xd8; 131_072];
    let object = field(&[6], 3);
    let payload = field(&[0x0c], 2);
    let prefix = WeakPrefix::MapMembership;
    with_pin(
        |db| {
            symbol(db, 2, 65_536, Some(&text));
            point(
                db,
                Space::Execution,
                &[b"script-symbol-registry/".as_slice(), &text].concat(),
                &2_u64.to_be_bytes(),
            );
            map_pair(db, &object, &payload);
        },
        |pin| {
            let (progress, work) = verified(pin, prefix);
            assert_point(progress, &address(0x1c, 1, &object), Some(&payload));
            // Charge the text body, construction of the registry key, and
            // the exact probe that binds that whole key to the Symbol ID.
            assert!(work.logical_bytes >= 3 * text.len() as u64, "{work:?}");
            for insufficient in [text.len() as u64 - 1, work.logical_bytes - 1] {
                let (progress, attempted) = pin.next_verified_weak_point(
                    BINDING,
                    prefix,
                    None,
                    Budget {
                        logical_bytes: insufficient,
                        ..FULL
                    },
                );
                assert_eq!(progress, Ok(WeakPointProgress::Deferred));
                assert!(attempted.logical_bytes <= insufficient, "{attempted:?}");
            }
            assert_eq!(verified(pin, prefix).1, work);
        },
    );
}
