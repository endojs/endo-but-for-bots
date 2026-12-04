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
