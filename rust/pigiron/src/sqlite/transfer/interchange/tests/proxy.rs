//! Layout-3 transfer tests for stored Proxy and revoker identities.

use super::*;

const PROXY_SETUP: &str = r#"
    function Build(n) { this.n = n; }
    const pair = Proxy.revocable(Build, {});
    const p = pair.proxy;
    const revoke = pair.revoke;
    const symbol = Symbol('key');
    revoke[symbol] = p;
    const revokerPrototype = {marker: 5};
    Reflect.setPrototypeOf(revoke, revokerPrototype);
    const accessor = Object.defineProperty({}, 'value', {get: new Proxy(() => 7, {})});
    const long = new Proxy(Reflect.getOwnPropertyDescriptor, Object.prototype);
    const output = new Proxy(out, {});
    const spare = {};
    let finish;
    const pending = new Promise(resolve => { finish = resolve; });
    let resumed = false;
    async function wait() {
        const captured = long;
        await pending;
        resumed = captured === long && typeof captured(accessor, 'value').get === 'function';
    }
    wait();
    true;
"#;
const PROXY_LIVE: &str = r#"
    (new p(8)).n === 8 &&
        accessor.value === 7 &&
        typeof long(accessor, 'value').get === 'function' &&
        revoke[symbol] === p && pair.revoke === revoke && !resumed &&
        Reflect.getPrototypeOf(revoke) === revokerPrototype && revoke.marker === 5;
"#;
const PROXY_REVOKE: &str = "finish(); revoke(); output(new Uint8Array([21])); true;";
const PROXY_DEAD: &str = r#"
    let threw = false;
    try { new p(0); } catch (e) { threw = e instanceof TypeError; }
    threw && resumed && typeof p === 'function' && revoke[symbol] === p && revoke() === undefined;
"#;

fn evaluate_proxy(group: &mut impl StoreGroup, source: &str) {
    use crate::vm::{evaluate, DeliveryProgress, Evaluation};
    let result = evaluate(group, 1, source, 100_000).unwrap();
    assert!(
        matches!(
            result,
            (
                DeliveryProgress::Quiescent { .. },
                Some(Evaluation::Completed(Value::Bool(true)))
            )
        ),
        "{source}: {result:?}"
    );
}

fn publish_proxy(group: impl StoreGroup, revision: &str) {
    let version = group.checkpoint_format().to_owned();
    let publication = group.commit(
        NextHead {
            revision: revision.into(),
            format_version: version,
            consumer: Vec::new(),
        },
        &[],
    );
    assert!(
        matches!(publication, Publication::Committed(_)),
        "{publication:?}"
    );
}

fn export_proxy(source: &SqliteStore, enrolled: bool) -> LogicalCheckpoint {
    use crate::vm::{create_proxy_compartment, Endowment};
    let mut group = source.begin(None).unwrap();
    let profile = ScriptProfile::Proxy62;
    if enrolled {
        initialize_consumer_for_profile(&mut group, Lineage::new([56; 32]), profile).unwrap();
    }
    create_proxy_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: 17,
        }],
    )
    .unwrap();
    for script in [PROXY_SETUP, PROXY_LIVE, PROXY_REVOKE, PROXY_DEAD] {
        let artifact = compile_artifact_for_profile(script, profile).unwrap();
        install_for_profile(&mut group, 1, &artifact, profile).unwrap();
    }
    evaluate_proxy(&mut group, PROXY_SETUP);
    publish_proxy(group, "proxy-live");
    source.export_transfer(LINEAGE).unwrap()
}

fn open_proxy_group<'a>(
    store: &'a SqliteStore,
    head: &Head,
    enrolled: bool,
) -> crate::sqlite::SqliteGroup<'a> {
    if enrolled {
        crate::vm::open_consumer(store, head, Lineage::new([56; 32])).unwrap()
    } else {
        store.begin(Some(&head.revision)).unwrap()
    }
}

#[test]
fn proxy62_layout3_transfer_preserves_live_and_revoked_headers() {
    for enrolled in [false, true] {
        let source = Fixture::new();
        let live = export_proxy(&source.open(), enrolled);
        assert_eq!(
            live.head.format_version,
            if enrolled {
                PROXY_CONSUMER_MESSAGE_DELIVERY_FORMAT
            } else {
                PROXY_FORMAT
            }
        );
        assert!(live
            .points
            .iter()
            .any(|(key, record)| key.space == Space::Heap
                && key.key[0] == 1
                && record[0] == pigiron_proxy_record::PROXY_TAG
                && record.len() > 25));
        let imported = Fixture::new();
        imported.open().import_transfer(&live, LINEAGE).unwrap();
        let receiver = imported.open();
        assert_eq!(live, receiver.export_transfer(LINEAGE).unwrap());
        let head = receiver.snapshot().unwrap().unwrap();
        let mut group = open_proxy_group(&receiver, &head, enrolled);
        evaluate_proxy(&mut group, PROXY_LIVE);
        evaluate_proxy(&mut group, PROXY_REVOKE);
        publish_proxy(group, "proxy-dead");
        let revoked = receiver.export_transfer(LINEAGE).unwrap();
        assert!(revoked
            .points
            .iter()
            .any(|(key, record)| key.space == Space::Heap
                && key.key[0] == 1
                && record == &[pigiron_proxy_record::PROXY_TAG, 2, 0]));
        assert!(revoked
            .points
            .iter()
            .any(|(key, record)| key.space == Space::Heap
                && key.key[0] == 1
                && record == &[pigiron_proxy_record::REVOKER_TAG, 0]));
        let imported_again = Fixture::new();
        imported_again
            .open()
            .import_transfer(&revoked, LINEAGE)
            .unwrap();
        let receiver = imported_again.open();
        let head = receiver.snapshot().unwrap().unwrap();
        assert_eq!(revoked, receiver.export_transfer(LINEAGE).unwrap());
        let batch = receiver.batch(&head, "proxy-dead").unwrap().unwrap();
        assert_eq!(batch[0].tag, 17);
        assert_eq!(batch[0].payload, [21]);
        evaluate_proxy(
            &mut open_proxy_group(&receiver, &head, enrolled),
            PROXY_DEAD,
        );
    }
}

#[test]
fn proxy62_transfer_rejects_bad_headers_ownership_and_authority() {
    use pigiron_proxy_record::{ObjectReference, ProxyRecord, MAX_RECORD_BYTES, REVOKER_TAG};
    use pigiron_proxy_slots::{ProxyKind, ProxyLinks, ProxySlots, RevokerSlot};
    let source = Fixture::new();
    let store = source.open();
    let checkpoint = export_proxy(&store, false);
    let (revoker, active) = checkpoint
        .points
        .iter()
        .find(|(point, record)| {
            point.space == Space::Heap && point.key[0] == 1 && record.first() == Some(&REVOKER_TAG)
        })
        .unwrap();
    let Some(ProxyRecord::Revoker(RevokerSlot::Active(proxy))) =
        pigiron_proxy_record::decode(active)
    else {
        panic!("missing active link");
    };
    let proxy = crate::heap::object_key(proxy.into(), 1);
    let spare = checkpoint
        .points
        .iter()
        .rev()
        .find(|(point, record)| {
            point.space == Space::Heap && point.key[0] == 1 && record.as_slice() == [1]
        })
        .unwrap()
        .0;
    let destination = Fixture::new();
    let destination = destination.open();

    let mut invalid = copy_checkpoint(&checkpoint);
    invalid.points.insert(spare.clone(), active.clone());
    reject_import(
        &destination,
        &invalid,
        StoreErrorKind::Corrupt,
        "multiple active revokers",
    );
    let mut invalid = copy_checkpoint(&checkpoint);
    invalid
        .points
        .insert(proxy.clone(), vec![pigiron_proxy_record::PROXY_TAG, 2, 0]);
    reject_import(
        &destination,
        &invalid,
        StoreErrorKind::Corrupt,
        "refers to a revoked Proxy",
    );
    let mut invalid = copy_checkpoint(&checkpoint);
    invalid.points.get_mut(&proxy).unwrap()[1] = 0;
    reject_import(
        &destination,
        &invalid,
        StoreErrorKind::Corrupt,
        "roles do not match",
    );
    let mut invalid = copy_checkpoint(&checkpoint);
    let mut companion = proxy.clone();
    companion.key[0] = 9;
    invalid.points.insert(companion, vec![1]);
    reject_import(
        &destination,
        &invalid,
        StoreErrorKind::Corrupt,
        "wrapper companions",
    );
    let mut invalid = copy_checkpoint(&checkpoint);
    let mut companion = revoker.clone();
    companion.key[0] = 10; // Own-key count.
    invalid.points.remove(&companion).unwrap();
    reject_import(
        &destination,
        &invalid,
        StoreErrorKind::Corrupt,
        "revoker own property index disagrees",
    );
    let mut invalid = copy_checkpoint(&checkpoint);
    let (_, code) = invalid
        .points
        .iter_mut()
        .find(|(point, _)| point.space == Space::Code)
        .unwrap();
    code[10] = 61; // Profile field after the magic and wire version.
    reject_import(
        &destination,
        &invalid,
        StoreErrorKind::Corrupt,
        "invalid transfer artifact",
    );
    let mut invalid = copy_checkpoint(&checkpoint);
    invalid.points.get_mut(revoker).unwrap().push(0);
    reject_import(
        &destination,
        &invalid,
        StoreErrorKind::Corrupt,
        "invalid Proxy or revoker header",
    );

    for (reference, diagnostic) in [
        (
            ObjectReference::Intrinsic("TypedArray.prototype.toString"),
            "unknown Proxy intrinsic reference",
        ),
        (
            ObjectReference::Heap(core::num::NonZeroU64::MAX),
            "exceeds the allocation frontier",
        ),
    ] {
        let mut invalid = copy_checkpoint(&checkpoint);
        let mut bytes = [0; MAX_RECORD_BYTES];
        let length = pigiron_proxy_record::encode(
            &ProxyRecord::Proxy(ProxySlots {
                kind: ProxyKind::NonCallable,
                links: ProxyLinks::Live {
                    target: reference,
                    handler: ObjectReference::Intrinsic("Object.prototype"),
                },
            }),
            &mut bytes,
        )
        .unwrap();
        invalid
            .points
            .insert(proxy.clone(), bytes[..length].to_vec());
        reject_import(&destination, &invalid, StoreErrorKind::Corrupt, diagnostic);
    }

    let mut invalid = copy_checkpoint(&checkpoint);
    let (_, output) = invalid
        .points
        .iter_mut()
        .find(|(point, record)| {
            point.space == Space::Heap
                && point.key[0] == 1
                && matches!(
                    pigiron_proxy_record::decode(record),
                    Some(ProxyRecord::Proxy(ProxySlots {
                        links: ProxyLinks::Live {
                            target: ObjectReference::ByteOut { .. },
                            ..
                        },
                        ..
                    }))
                )
        })
        .unwrap();
    output[17] ^= 1;
    reject_import(
        &destination,
        &invalid,
        StoreErrorKind::Corrupt,
        "missing endowment authority",
    );

    let predecessor = Fixture::new();
    let mut invalid = export(&predecessor.open(), true, true);
    invalid.points.insert(revoker.clone(), active.clone());
    reject_import(
        &destination,
        &invalid,
        StoreErrorKind::Corrupt,
        "predecessor transfer",
    );
}

#[test]
fn proxy62_export_rejects_malformed_stored_header() {
    use pigiron_proxy_record::PROXY_TAG;

    let source = Fixture::new();
    let store = source.open();
    let valid = export_proxy(&store, false);
    let (point, _) = valid
        .points
        .iter()
        .find(|(point, record)| {
            point.space == Space::Heap && point.key[0] == 1 && record.first() == Some(&PROXY_TAG)
        })
        .unwrap();
    let writer = Connection::open(&store.path).unwrap();
    assert_eq!(
        writer
            .pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
            .unwrap(),
        3
    );
    assert_eq!(
        writer
            .execute(
                "UPDATE pigiron_record SET value = ?1 WHERE space = 1 AND key = ?2",
                rusqlite::params![vec![PROXY_TAG], &point.key],
            )
            .unwrap(),
        1
    );
    let error = store.export_transfer(LINEAGE).unwrap_err();
    assert_eq!(error.kind, StoreErrorKind::Corrupt);
    assert!(
        error.diagnostic.contains("invalid Proxy or revoker header"),
        "{error:?}"
    );
}

/// Use the same source and inherited native root under each real tuple so the
/// predecessor controls differ only by the profile selected at provisioning.
fn boundary_image(
    store: &SqliteStore,
    profile: ScriptProfile,
    enrolled: bool,
) -> LogicalCheckpoint {
    let mut group = store.begin(None).unwrap();
    if enrolled {
        initialize_consumer_for_profile(&mut group, Lineage::new([56; 32]), profile).unwrap();
    }
    match profile {
        ScriptProfile::Json61 => crate::vm::create_json_compartment(&mut group, 1, &[]),
        ScriptProfile::Proxy62 => crate::vm::create_proxy_compartment(&mut group, 1, &[]),
        _ => unreachable!(),
    }
    .unwrap();
    let source = "const boundaryObject = {}; true;";
    let code = compile_artifact_for_profile(source, profile).unwrap();
    install_for_profile(&mut group, 1, &code, profile).unwrap();
    evaluate_proxy(&mut group, source);
    group.begin_delivery().unwrap();
    let id = profile.manifest().intrinsic("Reflect.apply").unwrap();
    Heap::new(&mut group)
        .set_root("shared", &Value::Native(Native::from_manifest_id(id)))
        .unwrap();
    group.finish_delivery().unwrap();
    publish_proxy(group, "boundary");
    store.export_transfer(LINEAGE).unwrap()
}

// check: PROXY-INTRINSICS-1, PROXY-DURABLE-1
#[test]
fn profile61_rejects_profile62_headers_names_code_and_source_grants() {
    const NAMES: &[&str] = &[
        "Object.assign",
        "Object.isSealed",
        "Object.seal",
        "Proxy",
        "Proxy.revocable",
        "Reflect.defineProperty",
        "Reflect.deleteProperty",
        "Reflect.get",
        "Reflect.getOwnPropertyDescriptor",
        "Reflect.getPrototypeOf",
        "Reflect.has",
        "Reflect.isExtensible",
        "Reflect.preventExtensions",
        "Reflect.set",
        "Reflect.setPrototypeOf",
    ];
    for enrolled in [false, true] {
        let old_fixture = Fixture::new();
        let new_fixture = Fixture::new();
        let old = boundary_image(&old_fixture.open(), ScriptProfile::Json61, enrolled);
        let new = boundary_image(&new_fixture.open(), ScriptProfile::Proxy62, enrolled);
        assert_eq!(
            old.head.format_version,
            if enrolled {
                "61+consumer-invoke-1"
            } else {
                "61"
            }
        );
        assert_eq!(
            new.head.format_version,
            if enrolled {
                "62+consumer-invoke-1"
            } else {
                "62"
            }
        );
        let fixture = Fixture::new();
        let destination = fixture.open();
        let root = named_root("shared");
        assert_eq!(old.points[&root], b"\x07\x11Reflect.apply");
        assert_eq!(new.points[&root], old.points[&root]);
        let ordinary = old
            .points
            .iter()
            .find(|(key, value)| {
                key.space == Space::Heap && key.key.first() == Some(&1) && value.as_slice() == [1]
            })
            .expect("a valid allocated ordinary object")
            .0;
        for header in [&[0x23, 0, 0][..], &[0x24, 0][..]] {
            let mut image = copy_checkpoint(&old);
            image.points.insert(ordinary.clone(), header.to_vec());
            reject_import(
                &destination,
                &image,
                StoreErrorKind::Corrupt,
                "predecessor transfer",
            );
        }
        for name in NAMES {
            let bytes = [b"\x07\x11", name.as_bytes()].concat();
            let mut image = copy_checkpoint(&old);
            image.points.insert(root.clone(), bytes.clone());
            reject_import(
                &destination,
                &image,
                StoreErrorKind::Corrupt,
                "unknown intrinsic identity",
            );
            let mut image = copy_checkpoint(&new);
            image.points.insert(root.clone(), bytes);
            image.validate_sqlite_image().unwrap();
        }
        for (image, foreign) in [(&old, &new), (&new, &old)] {
            // Manifest and fuel schedule are selected by the persisted format.
            // A coherent head/history relabel must still fail at the Code boundary.
            let mut relabeled = copy_checkpoint(image);
            relabeled
                .head
                .format_version
                .clone_from(&foreign.head.format_version);
            relabeled
                .history
                .get_mut(&relabeled.head.revision)
                .unwrap()
                .head = relabeled.head.clone();
            reject_import(
                &destination,
                &relabeled,
                StoreErrorKind::Corrupt,
                "invalid transfer artifact",
            );
            let foreign_code = foreign
                .points
                .iter()
                .find(|(key, _)| key.space == Space::Code)
                .unwrap();
            let source_grant =
                |key: &PointKey| key.space == Space::Execution && key.key.starts_with(b"admit:");
            let own_grant = image.points.keys().find(|key| source_grant(key)).unwrap();
            let foreign_grant = foreign.points.keys().find(|key| source_grant(key)).unwrap();
            assert_ne!(own_grant, foreign_grant);
            let mut invalid = copy_checkpoint(image);
            invalid
                .points
                .insert(foreign_code.0.clone(), foreign_code.1.clone());
            reject_import(
                &destination,
                &invalid,
                StoreErrorKind::Corrupt,
                "invalid transfer artifact",
            );
            let mut invalid = copy_checkpoint(image);
            let identity = invalid.points.remove(own_grant).unwrap();
            invalid.points.insert(foreign_grant.clone(), identity);
            reject_import(
                &destination,
                &invalid,
                StoreErrorKind::Corrupt,
                "admission source digest does not match",
            );
            let mut invalid = copy_checkpoint(image);
            invalid
                .points
                .insert(own_grant.clone(), foreign_code.0.key.clone());
            reject_import(
                &destination,
                &invalid,
                StoreErrorKind::Corrupt,
                "missing transfer admission artifact",
            );
        }
        destination.import_transfer(&old, LINEAGE).unwrap();
        assert_eq!(old, destination.export_transfer(LINEAGE).unwrap());
    }
}
