//! Native qualification for the fixed byte view limits and checkpoint tuple.
#![cfg(all(
    feature = "checkpoint-transfer",
    feature = "native-sqlite",
    not(target_arch = "wasm32")
))]

#[cfg(all(feature = "browser-cli", feature = "conformance-cli"))]
use std::{env, fs, num::NonZeroU128, path::Path, process::Command};

use pigiron::{
    heap::{Heap, Value},
    program_wire::{
        compile_artifact_for_profile, install_for_profile, CompiledArtifact, ScriptProfile,
    },
    sqlite::SqliteStore,
    store::{NextHead, PointKey, Publication, Space, StoreGroup},
    vm::{
        compartment_global, create_large_byte_views_compartment, initialize_consumer_for_profile,
        open_consumer, run_delivery, DeliveryProgress, Endowment, Lineage,
    },
};

#[cfg(all(feature = "browser-cli", feature = "conformance-cli"))]
use pigiron::{
    store::transfer::LogicalCheckpoint,
    vm::{recover_resolver, retain_resolver, run_resolver_delivery, Origin, PinEntropy, Scalar},
};
#[cfg(feature = "conformance-cli")]
use pigiron::{
    store::{MemoryStore, Store},
    vm::{
        create_array_callback_methods_compartment, create_json_compartment,
        create_object_enumeration_compartment, create_proxy_compartment, evaluate, Evaluation,
    },
};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const PROFILE: ScriptProfile = ScriptProfile::LargeByteViews50;
#[cfg(feature = "conformance-cli")]
const PREDECESSOR: ScriptProfile = ScriptProfile::ArrayCallbackMethods49;
const BUDGET: u64 = 5_000_000;
const MAX_BYTES: u32 = 100 * 1024 * 1024;
const TAG: u32 = 50;
const LINEAGE: Lineage = Lineage::new([50; 32]);
#[cfg(all(feature = "browser-cli", feature = "conformance-cli"))]
const ORIGIN: Origin = Origin::new(LINEAGE, 1);
const LINEAGE_HEX: &str = "3232323232323232323232323232323232323232323232323232323232323232";

fn install(group: &mut impl StoreGroup, profile: ScriptProfile, source: &str) -> CompiledArtifact {
    let artifact = compile_artifact_for_profile(source, profile).unwrap();
    install_for_profile(group, 1, &artifact, profile).unwrap();
    artifact
}

#[cfg(feature = "conformance-cli")]
fn completed(
    group: &mut impl StoreGroup,
    profile: ScriptProfile,
    source: &str,
    expected: Value,
) -> u64 {
    let result = evaluate(group, 1, source, BUDGET).unwrap();
    let (DeliveryProgress::Quiescent { fuel }, Some(Evaluation::Completed(value))) = result else {
        panic!("{source}: {result:?}");
    };
    assert_eq!(value, expected, "{source}");
    assert_eq!(fuel.schedule, profile.schedule());
    fuel.consumed
}

#[cfg(feature = "conformance-cli")]
fn exhausted(
    group: &mut impl StoreGroup,
    profile: ScriptProfile,
    source: &str,
    expected_resource: &str,
) {
    let result = evaluate(group, 1, source, BUDGET).unwrap();
    let (DeliveryProgress::ResourceExhausted { resource, fuel }, None) = result else {
        panic!("{source}: {result:?}");
    };
    assert_eq!(resource, expected_resource, "{source}");
    assert_eq!(fuel.schedule, profile.schedule());
}

#[cfg(feature = "conformance-cli")]
#[test]
fn own_key_snapshots_charge_virtual_indices_before_enforcing_the_limit() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_large_byte_views_compartment(&mut group, 1, &[]).unwrap();
    let small = r#"
        const bytes = new Uint8Array(2);
        bytes.extra = 1;
        const keys = Object.keys(bytes);
        keys.length === 3 && keys[0] === "0" && keys[1] === "1" && keys[2] === "extra";
    "#;
    install(&mut group, PROFILE, small);
    completed(&mut group, PROFILE, small, Value::Bool(true));

    let source = "Reflect.ownKeys(new Uint8Array(65537));";
    install(&mut group, PROFILE, source);
    let result = evaluate(&mut group, 1, source, BUDGET).unwrap();
    let (DeliveryProgress::ResourceExhausted { resource, fuel }, None) = result else {
        panic!("{source}: {result:?}");
    };
    assert_eq!(resource, "own-properties");
    assert_eq!(fuel.schedule, PROFILE.schedule());

    let result = evaluate(&mut group, 1, source, fuel.consumed - 1).unwrap();
    let (DeliveryProgress::FuelExhausted { fuel: short_fuel }, None) = result else {
        panic!("{source}: {result:?}");
    };
    assert_eq!(short_fuel.schedule, PROFILE.schedule());
    assert_eq!(fuel.consumed - short_fuel.consumed, 65_537);
}

#[cfg(feature = "conformance-cli")]
#[test]
fn direct_allocations_use_the_installed_profiles_limit_and_byte_tariff() {
    assert_eq!(PROFILE.schedule(), "pigiron-script-work-50");
    for (profile, wire_id, max) in [
        (PREDECESSOR, 49, 65_536),
        (PROFILE, 50, MAX_BYTES),
        (ScriptProfile::Json61, 61, MAX_BYTES),
        (ScriptProfile::Proxy62, 62, MAX_BYTES),
        (ScriptProfile::ObjectEnumeration63, 63, MAX_BYTES),
        (ScriptProfile::RegExpModifiers64, 64, MAX_BYTES),
        (ScriptProfile::ArraySearch65, 65, MAX_BYTES),
        (ScriptProfile::NumericGlobals66, 66, MAX_BYTES),
        (ScriptProfile::WeakCollections67, 67, MAX_BYTES),
        (ScriptProfile::FinalizationRegistry68, 68, MAX_BYTES),
    ] {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        match profile {
            PREDECESSOR => create_array_callback_methods_compartment(&mut group, 1, &[]),
            PROFILE => create_large_byte_views_compartment(&mut group, 1, &[]),
            ScriptProfile::Json61 => create_json_compartment(&mut group, 1, &[]),
            ScriptProfile::Proxy62 => create_proxy_compartment(&mut group, 1, &[]),
            ScriptProfile::ObjectEnumeration63 => {
                create_object_enumeration_compartment(&mut group, 1, &[])
            }
            ScriptProfile::RegExpModifiers64 => {
                pigiron::vm::create_regexp_modifiers_compartment(&mut group, 1, &[])
            }
            ScriptProfile::ArraySearch65 => {
                pigiron::vm::create_array_search_compartment(&mut group, 1, &[])
            }
            ScriptProfile::FinalizationRegistry68 => {
                pigiron::vm::create_finalization_cells_compartment(&mut group, 1, &[])
            }
            ScriptProfile::WeakCollections67 => {
                pigiron::vm::create_weak_collections_compartment(&mut group, 1, &[])
            }
            ScriptProfile::NumericGlobals66 => {
                pigiron::vm::create_numeric_globals_compartment(&mut group, 1, &[])
            }
            _ => unreachable!(),
        }
        .unwrap();
        for constructor in ["ArrayBuffer", "Uint8Array"] {
            let source = format!("new {constructor}(byteCount).byteLength;");
            let artifact = install(&mut group, profile, &source);
            assert_eq!(&artifact.bytes()[..8], b"PIGIRON\0");
            assert_eq!(
                &artifact.bytes()[8..20],
                &[2, 0, wire_id, 0, 1, 0, 0, 0, 0, 0, 0, 0]
            );
            let mut baseline = None;
            for length in [
                0,
                65_536,
                65_537,
                1_048_575,
                1_048_576,
                1_048_577,
                MAX_BYTES - 1,
                MAX_BYTES,
                MAX_BYTES + 1,
            ] {
                let setup = format!("globalThis.byteCount = {length};");
                install(&mut group, profile, &setup);
                completed(
                    &mut group,
                    profile,
                    &setup,
                    Value::Number(f64::from(length)),
                );
                if length > max {
                    exhausted(&mut group, profile, &source, "view-bytes");
                } else {
                    let fuel = completed(
                        &mut group,
                        profile,
                        &source,
                        Value::Number(f64::from(length)),
                    );
                    let baseline = *baseline.get_or_insert(fuel);
                    assert_eq!(fuel, baseline + u64::from(length.div_ceil(64)));
                    if matches!(
                        profile,
                        PROFILE
                            | ScriptProfile::ObjectEnumeration63
                            | ScriptProfile::RegExpModifiers64
                            | ScriptProfile::ArraySearch65
                            | ScriptProfile::NumericGlobals66
                            | ScriptProfile::WeakCollections67
                            | ScriptProfile::FinalizationRegistry68
                    ) && length == MAX_BYTES
                    {
                        println!(
                            "{} {constructor}({length}): {fuel} credits ({baseline} at length zero)",
                            profile.schedule()
                        );
                    }
                }
            }
        }
    }
}

fn create(group: &mut impl StoreGroup) {
    create_large_byte_views_compartment(
        group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: TAG,
        }],
    )
    .unwrap();
}

fn publish(group: impl StoreGroup, format: &str, revision: &str) {
    assert_eq!(group.checkpoint_format(), format);
    let result = group.commit(
        NextHead {
            revision: revision.into(),
            format_version: format.into(),
            consumer: vec![],
        },
        &[],
    );
    assert!(matches!(result, Publication::Committed(_)), "{result:?}");
}

#[cfg(feature = "conformance-cli")]
#[test]
fn byte_and_output_limits_rollback_writes_and_queued_syscalls() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create(&mut group);
    let setup =
        "const bytes = new Uint8Array(104857600); bytes[104857599] = 7; var marker = 11; void 0;";
    install(&mut group, PROFILE, setup);
    completed(&mut group, PROFILE, setup, Value::Undefined);
    for (oversized, resource) in [
        ("new ArrayBuffer(104857601);", "view-bytes"),
        ("new Uint8Array(104857601);", "view-bytes"),
        (
            "const source = []; Object.defineProperty(source, Symbol.iterator, { value: undefined });
             source.length = 104857601; new Uint8Array(source);",
            "view-bytes",
        ),
        ("out(bytes);", "output-bytes"),
    ] {
        let source = format!(
            "bytes[104857599] = 99; marker = 99; out(new Uint8Array([99])); {oversized}"
        );
        install(&mut group, PROFILE, &source);
        exhausted(&mut group, PROFILE, &source, resource);
    }
    publish(group, "50", "rejected");

    let head = store.snapshot().unwrap().unwrap();
    assert!(store.batch(&head, "rejected").unwrap().is_none());
    let mut group = store.begin(Some(&head.revision)).unwrap();
    let followup = r#"
        let source = [9];
        Object.defineProperty(source, Symbol.iterator, { value: undefined });
        source.length = 65537;
        source[65536] = 19;
        let initialized = new Uint8Array(source);
        out(new Uint8Array([bytes[104857599], marker, initialized[0], initialized[65536]]));
        bytes[104857599] === 7 && marker === 11 && initialized.length === 65537 &&
            initialized[4096] === 0;
    "#;
    install(&mut group, PROFILE, followup);
    completed(&mut group, PROFILE, followup, Value::Bool(true));
    publish(group, "50", "accepted");
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, "accepted").unwrap().unwrap();
    assert_eq!(batch.len(), 1);
    assert_eq!((batch[0].tag, batch[0].ordinal), (TAG, 0));
    assert_eq!(batch[0].payload, [7, 11, 9, 19]);
}

#[cfg(feature = "conformance-cli")]
#[test]
fn full_sparse_copy_preserves_contents_and_writes_only_populated_pages() {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create(&mut group);
    let setup = r#"
        const original = new Uint8Array(104857600);
        original[0] = 1;
        original[4096] = 2;
        original[104857599] = 3;
        void 0;
    "#;
    let copy = "const copied = new Uint8Array(original); void 0;";
    let verify = r#"
        if (copied.length !== 104857600 || copied.buffer === original.buffer ||
            copied[0] !== 1 || copied[4096] !== 2 || copied[8192] !== 0 ||
            copied[104857599] !== 3) throw 1;
        original[104857599] = 4;
        copied[0] = 5;
        copied[104857599] === 3 && original[0] === 1;
    "#;
    for source in [setup, copy, verify] {
        install(&mut group, PROFILE, source);
    }
    completed(&mut group, PROFILE, setup, Value::Undefined);
    let mut group = cold::Observed::new(group);
    let fuel = completed(&mut group, PROFILE, copy, Value::Undefined);
    let page_key =
        |key: &PointKey| key.space == Space::Heap && key.key.len() == 13 && key.key[0] == 5;
    let reads: Vec<_> = group
        .trace
        .reads
        .iter()
        .filter(|(key, _)| page_key(key))
        .collect();
    let writes: Vec<_> = group
        .trace
        .writes
        .iter()
        .filter(|(key, _)| page_key(key))
        .collect();
    assert_eq!(reads.len(), 25_600);
    assert_eq!(
        reads
            .iter()
            .filter(|(_, bytes)| *bytes == Some(4_096))
            .count(),
        3
    );
    assert_eq!(writes.len(), 3);
    assert!(writes.iter().all(|(_, bytes)| *bytes == Some(4_096)));
    println!(
        "100 MiB sparse copy: {fuel} credits, {} backing page probes, {} page writes",
        reads.len(),
        writes.len()
    );
    completed(&mut group, PROFILE, verify, Value::Bool(true));
}

#[cfg(all(feature = "browser-cli", feature = "conformance-cli"))]
const SEED: &str = r#"
    const largeBuffer = new ArrayBuffer(104857600);
    const large = new Uint8Array(largeBuffer);
    const largeTail = new Uint8Array(largeBuffer, 104853503);
    if (large[0] !== 0 || largeTail[0] !== 0 || largeTail[1] !== 0 ||
        large[104857599] !== 0) throw 3;
    large[0] = 101;
    largeTail[0] = 102;
    largeTail[1] = 103;
    large[104857599] = 104;
    const buffer = new ArrayBuffer(1048576);
    const whole = new Uint8Array(buffer);
    const left = new Uint8Array(buffer, 4095, 4);
    const right = new Uint8Array(buffer, 4096, 2);
    if (whole[0] !== 0 || left[0] !== 0 || right[0] !== 0 || whole[1048575] !== 0)
        throw 1;
    whole[0] = 11;
    left[0] = 21;
    left[1] = 31;
    whole[1048575] = 41;
    const copy = new Uint8Array(whole);
    right[0] = 51;
    copy[1048575] = 61;
    whole[8191] = 91;
    whole[8192] = 92;
    const unaligned = new Uint8Array(buffer, 4095, 4098);
    const unalignedCopy = new Uint8Array(unaligned);
    whole[8192] = 93;
    unalignedCopy[4096] = 94;
    unalignedCopy.buffer !== buffer && unalignedCopy.length === 4098 &&
        unalignedCopy[0] === 21 && unalignedCopy[1] === 51 && unalignedCopy[4095] === 0 &&
        unalignedCopy[4096] === 94 && unalignedCopy[4097] === 92 && whole[8191] === 91 &&
        left[1] === 51 && whole[4096] === 51 && whole[1048575] === 41 &&
        copy[4096] === 31 && copy[1048575] === 61;
"#;

#[cfg(all(feature = "browser-cli", feature = "conformance-cli"))]
const RESUME: &str = r#"
    if (large.buffer !== largeBuffer || largeTail.buffer !== largeBuffer ||
        large.byteLength !== 104857600 || largeTail.byteOffset !== 104853503 ||
        largeTail.byteLength !== 4097 || large[0] !== 101 || large[65536] !== 0 ||
        large[104853503] !== 102 || large[104853504] !== 103 ||
        largeTail[4096] !== 104 || large[104857600] !== undefined) throw 4;
    largeTail[4096] = 105;
    if (large[104857599] !== 105) throw 5;
    if (whole.buffer !== buffer || left.buffer !== buffer || right.buffer !== buffer ||
        copy.buffer === buffer || buffer.byteLength !== 1048576 ||
        whole.length !== 1048576 || copy.length !== 1048576 ||
        left.byteOffset !== 4095 || left.length !== 4 ||
        right.byteOffset !== 4096 || right.length !== 2 ||
        whole[0] !== 11 || whole[4095] !== 21 || whole[4096] !== 51 ||
        whole[12288] !== 0 || whole[1048575] !== 41 || whole[1048576] !== undefined ||
        copy[0] !== 11 || copy[4095] !== 21 || copy[4096] !== 31 || copy[1048575] !== 61)
        throw 2;
    if (unaligned.buffer !== buffer || unalignedCopy.buffer === buffer ||
        unalignedCopy.byteOffset !== 0 || unalignedCopy.byteLength !== 4098 ||
        unaligned[4096] !== 91 || unaligned[4097] !== 93 ||
        unalignedCopy[0] !== 21 || unalignedCopy[1] !== 51 || unalignedCopy[4095] !== 0 ||
        unalignedCopy[4096] !== 94 || unalignedCopy[4097] !== 92) throw 6;
    left[2] = 71;
    right[0] = 81;
    out(new Uint8Array([whole[4095], whole[4096], right[1], copy[4096], copy[1048575],
        large[104857599]]));
    left[1] === 81 && whole[4097] === 71 && copy[4097] === 0;
"#;

#[cfg(all(feature = "browser-cli", feature = "conformance-cli"))]
const PARK_RESOLVER: &str = r#"
    var resolveBytes;
    const gate = new Promise(resolve => { resolveBytes = resolve; });
    gate.then(marker => {
        out(new Uint8Array([marker, whole[1048575], copy[1048575], largeTail[4096]]));
    });
    void 0;
"#;

#[cfg(all(feature = "browser-cli", feature = "conformance-cli"))]
#[test]
#[ignore = "fresh subprocess entry for byte view transfer"]
fn large_byte_views_child() {
    let store = SqliteStore::open(env::var_os("PIGIRON_BYTE50_DATABASE").unwrap()).unwrap();
    let image_file = env::var_os("PIGIRON_BYTE50_IMAGE").unwrap();
    let image = serde_json::from_slice(&fs::read(image_file).unwrap()).unwrap();
    if store.snapshot().unwrap().is_none() {
        let checkpoint = LogicalCheckpoint::from_json(&image, LINEAGE_HEX).unwrap();
        store.import_transfer(&checkpoint, LINEAGE_HEX).unwrap();
    }
    assert_eq!(store.export_transfer(LINEAGE_HEX).unwrap().to_json(), image);
    let head = store.snapshot().unwrap().unwrap();
    let format = head.format_version.as_str();
    match format {
        "50" => {
            let mut group = store.begin(Some(&head.revision)).unwrap();
            completed(&mut group, PROFILE, RESUME, Value::Bool(true));
            publish(group, format, "resumed");
        }
        "50+consumer-invoke-1" => {
            let serial = NonZeroU128::new(1).unwrap();
            let pin = recover_resolver(&store, &head, ORIGIN, serial)
                .unwrap()
                .unwrap();
            let mut group = open_consumer(&store, &head, LINEAGE).unwrap();
            let progress = run_resolver_delivery(
                &mut group,
                ORIGIN,
                &pin,
                Scalar::NumberBits(50.0_f64.to_bits()),
                BUDGET,
            )
            .unwrap();
            let DeliveryProgress::Quiescent { fuel } = progress else {
                panic!("restored byte view resolver: {progress:?}");
            };
            assert_eq!(fuel.schedule, "pigiron-script-work-50+consumer-invoke-1");
            completed(&mut group, PROFILE, RESUME, Value::Bool(true));
            publish(group, format, "resumed");
        }
        _ => panic!("unexpected byte view checkpoint format {format}"),
    }
    let consumer = format == "50+consumer-invoke-1";
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, "resumed").unwrap().unwrap();
    assert_eq!(batch.len(), 1 + usize::from(consumer));
    if consumer {
        assert_eq!(batch[0].payload, [50, 41, 61, 104]);
    }
    assert_eq!(batch.last().unwrap().payload, [21, 81, 71, 31, 61, 105]);
    for (ordinal, record) in batch.iter().enumerate() {
        assert_eq!((record.tag, record.ordinal), (TAG, ordinal as u64));
    }
}

#[cfg(all(feature = "browser-cli", feature = "conformance-cli"))]
fn child(database: &Path, image: &Path) {
    let result = Command::new(env::current_exe().unwrap())
        .args(["--exact", "large_byte_views_child", "--ignored"])
        .env("PIGIRON_BYTE50_DATABASE", database)
        .env("PIGIRON_BYTE50_IMAGE", image)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
}

#[cfg(all(feature = "browser-cli", feature = "conformance-cli"))]
fn transferred_views(consumer: bool) {
    let source = cold::Fixture::new();
    let path = source.path();
    let store = SqliteStore::open(&path).unwrap();
    let mut group = store.begin(None).unwrap();
    let format = if consumer {
        initialize_consumer_for_profile(&mut group, LINEAGE, PROFILE).unwrap();
        "50+consumer-invoke-1"
    } else {
        "50"
    };
    create(&mut group);
    for script in [SEED, RESUME] {
        install(&mut group, PROFILE, script);
    }
    let before = store.work();
    let seed_cost = completed(&mut group, PROFILE, SEED, Value::Bool(true));
    let after = store.work();
    println!(
        "{format} sparse view and copy setup: {seed_cost} credits, {} bytes read, {} bytes written",
        after.read_bytes - before.read_bytes,
        after.written_bytes - before.written_bytes,
    );
    if consumer {
        install(&mut group, PROFILE, PARK_RESOLVER);
        completed(&mut group, PROFILE, PARK_RESOLVER, Value::Undefined);
        let name: Vec<_> = "resolveBytes".encode_utf16().collect();
        let pin = retain_resolver(&mut group, ORIGIN, &name, PinEntropy::new([50; 16]), "seed")
            .unwrap()
            .unwrap();
        assert_eq!(pin.serial().get(), 1);
    }
    publish(group, format, "seed");
    let image = store.export_transfer(LINEAGE_HEX).unwrap().to_json();
    assert_eq!(image["head"]["formatVersion"], format);
    let persisted_pages = image["points"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|point| {
            // Backing pages use heap namespace 1, tag 5, ObjectId, and a u32 page index.
            point[0][0] == 1 && point[0][1][0] == 5 && point[0][1].as_array().unwrap().len() == 13
        })
        .count();
    // Three pages for the 100 MiB buffer, four for the mutated 1 MiB source,
    // three for its earlier whole copy, and two for the unaligned copy.
    assert_eq!(persisted_pages, 12);
    let file = path.with_extension("json");
    let encoded = serde_json::to_vec(&image).unwrap();
    fs::write(&file, &encoded).unwrap();
    drop(store);
    let database_bytes = fs::metadata(&path).unwrap().len();
    println!(
        "{format} sparse checkpoint: {database_bytes} SQLite bytes, {} transfer bytes,          {persisted_pages} backing pages",
        encoded.len()
    );

    let target = cold::Fixture::new();
    child(&path, &file);
    child(&target.path(), &file);
    let image_after_resume = |path| {
        SqliteStore::open(path)
            .unwrap()
            .export_transfer(LINEAGE_HEX)
            .unwrap()
            .to_json()
    };
    let original = image_after_resume(path);
    let imported = image_after_resume(target.path());
    for key in ["head", "lineage", "points", "batches"] {
        assert_eq!(original[key], imported[key], "{key}");
    }
}

#[cfg(all(feature = "browser-cli", feature = "conformance-cli"))]
#[test]
fn base_checkpoint_restores_large_views_and_backing_identity() {
    transferred_views(false);
}

#[cfg(all(feature = "browser-cli", feature = "conformance-cli"))]
#[test]
fn consumer_checkpoint_restores_large_views_and_backing_identity() {
    transferred_views(true);
}

const PAGE_BYTES: u32 = 4096;
const PAGE_COUNT: u32 = MAX_BYTES / PAGE_BYTES;

const NATIVE_TRANSFER_RESUME: &str = r#"
    if (full.buffer !== backing || tail.buffer !== backing ||
        full.byteLength !== 104857600 || tail.byteOffset !== 104853503 ||
        tail.byteLength !== 4097 || full[0] !== 1 ||
        full[104857599] !== 0 || full[104857600] !== undefined ||
        tail[1] !== (dense ? (25599 % 251) + 1 : 3)) throw 1;
    tail[4096] = 201;
    out(new Uint8Array([full[0], tail[1], full[104857599]]));
"#;

fn run_native_delivery(group: &mut impl StoreGroup, source: &str) -> u64 {
    let progress = run_delivery(group, 1, source, BUDGET).unwrap();
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("{source}: {progress:?}");
    };
    assert_eq!(fuel.schedule, PROFILE.schedule());
    fuel.consumed
}

fn native_transfer(consumer: bool, dense: bool) {
    let source_fixture = cold::Fixture::new();
    let source = SqliteStore::open(source_fixture.path()).unwrap();
    let mut group = source.begin(None).unwrap();
    let format = if consumer {
        initialize_consumer_for_profile(&mut group, LINEAGE, PROFILE).unwrap();
        "50+consumer-invoke-1"
    } else {
        "50"
    };
    create(&mut group);
    let populate = if dense {
        format!(
            "for (let page = 0; page < {PAGE_COUNT}; ++page) {{
            full[page * {PAGE_BYTES}] = page % 251 + 1;
        }}"
        )
    } else {
        format!(
            "full[0] = 1; full[{}] = 2; full[{}] = 3;",
            MAX_BYTES / 2,
            MAX_BYTES - PAGE_BYTES
        )
    };
    let seed = format!(
        "const dense = {dense};
         const backing = new ArrayBuffer({MAX_BYTES});
         const full = globalThis.checkpointFull = new Uint8Array(backing);
         const tail = new Uint8Array(backing, {}, {});
         {populate}
         out(new Uint8Array([7]));",
        MAX_BYTES - PAGE_BYTES - 1,
        PAGE_BYTES + 1,
    );
    for script in [&seed, NATIVE_TRANSFER_RESUME] {
        install(&mut group, PROFILE, script);
    }
    let setup_fuel = run_native_delivery(&mut group, &seed);
    publish(group, format, "seed");
    let head = source.snapshot().unwrap().unwrap();
    let retained = source.batch(&head, "seed").unwrap().unwrap();
    assert_eq!(retained.len(), 1);
    assert_eq!(retained[0].payload, [7]);

    let destination = cold::Fixture::new();
    {
        let store = SqliteStore::open(destination.path()).unwrap();
        assert_eq!(store.snapshot().unwrap(), None);
        let checkpoint = source.export_transfer(LINEAGE_HEX).unwrap();
        store.import_transfer(&checkpoint, LINEAGE_HEX).unwrap();
        assert_eq!(source.snapshot().unwrap().as_ref(), Some(&head));
    }
    let store = SqliteStore::open(destination.path()).unwrap();
    assert_eq!(store.snapshot().unwrap().as_ref(), Some(&head));
    assert_eq!(store.batch(&head, "seed").unwrap(), Some(retained));
    let mut group = if consumer {
        open_consumer(&store, &head, LINEAGE).unwrap()
    } else {
        store.begin(Some(&head.revision)).unwrap()
    };
    let global = compartment_global(&mut group, 1).unwrap().unwrap();
    let mut heap = Heap::new(&mut group);
    let name: Vec<_> = "checkpointFull".encode_utf16().collect();
    let Value::Object(view) = heap.get_property(global, &name).unwrap() else {
        panic!("restored guest global is missing its full view");
    };
    let view = heap.uint8_view(view).unwrap();
    assert_eq!((view.offset, view.length), (0, MAX_BYTES));

    let mut pages_present = 0;
    for first in (0..PAGE_COUNT).step_by(256) {
        let pages = first..(first + 256).min(PAGE_COUNT);
        let keys: Vec<_> = pages
            .clone()
            .map(|page| PointKey {
                space: Space::Heap,
                key: cold::heap_key(5, view.buffer, &page.to_be_bytes()),
            })
            .collect();
        let records = group.read(&keys).unwrap();
        assert_eq!(records.len(), keys.len());
        for (page, record) in pages.zip(records) {
            let marker = if dense {
                Some((page % 251 + 1) as u8)
            } else if page == 0 {
                Some(1)
            } else if page == PAGE_COUNT / 2 {
                Some(2)
            } else if page == PAGE_COUNT - 1 {
                Some(3)
            } else {
                None
            };
            assert_eq!(record.is_some(), marker.is_some(), "backing page {page}");
            if let (Some(record), Some(marker)) = (record, marker) {
                assert_eq!(record.len(), PAGE_BYTES as usize, "backing page {page}");
                assert_eq!(record[0], marker, "backing page {page}");
                assert!(
                    record[1..].iter().all(|&byte| byte == 0),
                    "backing page {page}"
                );
                pages_present += 1;
            }
        }
    }

    let resume_fuel = run_native_delivery(&mut group, NATIVE_TRANSFER_RESUME);
    publish(group, format, "resumed");
    let resumed = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&resumed, "resumed").unwrap().unwrap();
    assert_eq!(batch.len(), 1);
    let tail_marker = if dense {
        ((PAGE_COUNT - 1) % 251 + 1) as u8
    } else {
        3
    };
    assert_eq!(batch[0].payload, [1, tail_marker, 201]);
    println!(
        "{format} dense={dense}: {pages_present} backing pages ({} payload bytes), \
         {setup_fuel} seed credits, {resume_fuel} resume credits",
        pages_present * PAGE_BYTES,
    );
}

#[test]
fn native_sqlite_typed_transfer_preserves_sparse_large_views() {
    for consumer in [false, true] {
        native_transfer(consumer, false);
    }
}

#[test]
#[ignore = "populates and transfers a 100 MiB SQLite checkpoint under both profile 50 tuples"]
fn native_sqlite_typed_transfer_preserves_dense_large_views() {
    for consumer in [false, true] {
        native_transfer(consumer, true);
    }
}
