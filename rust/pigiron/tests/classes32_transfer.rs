//! Class authority and builders survive explicit transfer and fresh store opens.
#![cfg(feature = "browser-cli")]

use pigiron::{
    compiler::ScriptProfile,
    program_wire::{compile_artifact_for_profile, install_for_profile},
    store::{
        transfer::LogicalCheckpoint, MemoryStore, NextHead, Publication, Store, StoreErrorKind,
        StoreGroup,
    },
    vm::{
        create_base_classes_compartment, open_consumer, run_delivery, DeliveryProgress, Endowment,
        Lineage,
    },
};
use serde_json::{json, Value};

const PROFILE: ScriptProfile = ScriptProfile::BaseClasses;
const BUDGET: u64 = 100_000;
const LINEAGE: &str = "class-transfer";
const CONSTRUCTOR: &[u8] = b"script-class-constructor/";
const MEMBER: &[u8] = b"script-class-member/";
const BUILDER: &[u8] = b"script-class-builder/";
const OWNER: &[u8] = b"script-class-builder-owner/";

const SETUP: &str = "
    let release, escaped, ready;
    const pending = new Promise(r => { release = r; });
    async function save() {
      ready = class C { first() {} [(escaped = () => C, await pending)]() {} };
    }
    save(); save();
    class D {
      static method() { return () => super.marker; }
    }
    Object.setPrototypeOf(D, { marker: 9 });
    const arrow = D.method();
    const key = Symbol('key');
    const object = { [key]: class {} };
    function* generate() { return class G { first() {} [yield 'key']() {} }; }
    const generator = generate();
    generator.next();
";
const RESUME: &str = "release('second'); generator.return(0);";
const CHECK: &str = "
    emit(new Uint8Array([
      arrow(), object[key].name === '[key]',
      Object.getOwnPropertySymbols(object)[0] === key,
      escaped() === ready, ready.prototype.second.name === 'second'
    ]));
";

fn publish(group: impl StoreGroup, revision: &str) {
    let format_version = group.checkpoint_format().to_owned();
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version,
                consumer: vec![],
            },
            &[]
        ),
        Publication::Committed(_)
    ));
}

fn execute(group: &mut impl StoreGroup, source: &str) {
    let progress = run_delivery(group, 1, source, BUDGET).unwrap();
    assert!(
        matches!(progress, DeliveryProgress::Quiescent { .. }),
        "{progress:?}"
    );
}

fn provision(group: &mut impl StoreGroup) {
    create_base_classes_compartment(
        group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 16,
        }],
    )
    .unwrap();
    for source in [SETUP, RESUME, CHECK] {
        let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
        install_for_profile(group, 1, &artifact, PROFILE).unwrap();
    }
    execute(group, SETUP);
}

fn run_after_transfer(store: &impl Store, enrollment: Option<Lineage>) {
    let open = || {
        let head = store.snapshot().unwrap().unwrap();
        if let Some(enrollment) = enrollment {
            open_consumer(store, &head, enrollment).unwrap()
        } else {
            store.begin(Some(&head.revision)).unwrap()
        }
    };
    let mut group = open();
    execute(&mut group, RESUME);
    publish(group, "resumed");
    let mut group = open();
    execute(&mut group, CHECK);
    publish(group, "checked");
    let head = store.snapshot().unwrap().unwrap();
    let outputs = store.batch(&head, "checked").unwrap().unwrap();
    assert_eq!(outputs.len(), 1);
    assert_eq!(outputs[0].payload, [9, 1, 1, 1, 1]);
}

fn point_key(row: &Value) -> Vec<u8> {
    serde_json::from_value(row[0][1].clone()).unwrap()
}

fn point(image: &Value, prefix: &[u8]) -> usize {
    image["points"]
        .as_array()
        .unwrap()
        .iter()
        .position(|row| point_key(row).starts_with(prefix))
        .unwrap()
}

fn assert_rejected(image: &Value, reason: &str) {
    let error = LogicalCheckpoint::from_json(image, LINEAGE)
        .err()
        .unwrap_or_else(|| panic!("transfer accepted {reason}"));
    assert_eq!(error.kind, StoreErrorKind::Corrupt, "{reason}");
}

fn make_image() -> Value {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group);
    publish(group, "saved");
    store.export_checkpoint(LINEAGE).unwrap().to_json()
}

#[test]
fn transfer_restores_private_builders_and_allows_abandoned_class_graphs() {
    let image = make_image();
    let checkpoint = LogicalCheckpoint::from_json(&image, LINEAGE).unwrap();
    let store = MemoryStore::from_checkpoint(checkpoint);
    run_after_transfer(&store, None);

    let completed = store.export_checkpoint(LINEAGE).unwrap().to_json();
    let points = completed["points"].as_array().unwrap();
    assert!(!points
        .iter()
        .any(|row| point_key(row).starts_with(BUILDER) || point_key(row).starts_with(OWNER)));
    assert!(points
        .iter()
        .any(|row| point_key(row).starts_with(CONSTRUCTOR) && row[1][24] == json!(3)));
    LogicalCheckpoint::from_json(&completed, LINEAGE).unwrap();
}

#[test]
fn transfer_rejects_class_namespace_and_authority_corruption() {
    let image = make_image();
    for prefix in [CONSTRUCTOR, MEMBER, OWNER, BUILDER] {
        let index = point(&image, prefix);
        let mut missing = image.clone();
        missing["points"].as_array_mut().unwrap().remove(index);
        assert_rejected(&missing, "missing companion or ownership edge");

        let mut wrong_namespace = image.clone();
        wrong_namespace["points"][index][0][0] = json!(1);
        assert_rejected(&wrong_namespace, "class point in heap space");
    }

    let builder = point(&image, BUILDER);
    let mut progress = image.clone();
    progress["points"][builder][1][15] = json!(255);
    assert_rejected(&progress, "incorrect member progress");

    let mut surplus = image.clone();
    let mut extra = image["points"][builder].clone();
    let mut key = point_key(&extra);
    *key.last_mut().unwrap() = 1;
    extra[0][1] = json!(key);
    surplus["points"].as_array_mut().unwrap().push(extra);
    assert_rejected(&surplus, "surplus builder slot");

    let ctor = point(&image, CONSTRUCTOR);
    let mut proto = image.clone();
    proto["points"][ctor][1][8] = json!(255);
    assert_rejected(&proto, "prototype beyond the object frontier");

    let member = point(&image, MEMBER);
    let member_key = point_key(&image["points"][member]);
    let member_constructor: Vec<u8> =
        serde_json::from_value(image["points"][member][1].clone()).unwrap();
    let home_key = [
        b"script-method-home/".as_slice(),
        &member_key[MEMBER.len()..],
    ]
    .concat();
    let constructor_key = [CONSTRUCTOR, &member_constructor[..8]].concat();
    let ctor = point(&image, &constructor_key);
    let home = point(&image, &home_key);
    let mut wrong_home = image.clone();
    let companion = image["points"][ctor][1].as_array().unwrap();
    wrong_home["points"][home][1] = json!(companion[16..24]);
    assert_rejected(&wrong_home, "class scope used as member home");

    let frame = point(&image, b"script-async-frame/");
    let mut wrong_count = image.clone();
    let last = wrong_count["points"][frame][1]
        .as_array_mut()
        .unwrap()
        .last_mut()
        .unwrap();
    assert_eq!(*last, json!(1));
    *last = json!(0);
    assert_rejected(&wrong_count, "frame count hides a verified builder");

    let rows = image["points"].as_array().unwrap();
    let ordinary_id = rows
        .iter()
        .find_map(|row| {
            let key = point_key(row);
            let id = key.strip_prefix(b"script-closure/")?;
            let has_role = [CONSTRUCTOR, MEMBER].iter().any(|prefix| {
                let companion = [*prefix, id].concat();
                rows.iter().any(|row| point_key(row) == companion)
            });
            (!has_role).then(|| id.to_vec())
        })
        .expect("ordinary source closure");
    let mut ordinary_with_companion = image.clone();
    let mut extra_companion = rows[ctor].clone();
    extra_companion[0][1] = json!([CONSTRUCTOR, &ordinary_id].concat());
    ordinary_with_companion["points"]
        .as_array_mut()
        .unwrap()
        .push(extra_companion);
    assert_rejected(&ordinary_with_companion, "ordinary closure with class data");
}

#[test]
fn transferred_builders_cannot_switch_constructors_from_the_same_site() {
    let image = make_image();
    let rows = image["points"].as_array().unwrap();
    let slots: Vec<_> = rows
        .iter()
        .enumerate()
        .filter_map(|(index, row)| {
            let key = point_key(row);
            let suffix = key.strip_prefix(BUILDER)?;
            (suffix.first() == Some(&0)).then_some(index)
        })
        .collect();
    let [left, right] = slots.as_slice() else {
        panic!("expected two async builders");
    };
    let left_slot: Vec<u8> = serde_json::from_value(rows[*left][1].clone()).unwrap();
    let right_slot: Vec<u8> = serde_json::from_value(rows[*right][1].clone()).unwrap();
    assert_eq!(left_slot[8..], right_slot[8..]);
    let left_owner = point(&image, &[OWNER, &left_slot[..8]].concat());
    let right_owner = point(&image, &[OWNER, &right_slot[..8]].concat());

    let mut swapped = image.clone();
    swapped["points"][*left][1] = json!(right_slot);
    swapped["points"][*right][1] = json!(left_slot);
    swapped["points"][left_owner][1] = rows[right_owner][1].clone();
    swapped["points"][right_owner][1] = rows[left_owner][1].clone();
    assert_rejected(
        &swapped,
        "same-site constructors exchanged between async frames",
    );
}

#[test]
fn predecessor_transfer_rejects_class_only_records_even_without_class_code() {
    let class_image = make_image();
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    pigiron::vm::create_uint8array_iteration_compartment(&mut group, 1, &[]).unwrap();
    publish(group, "predecessor");
    let predecessor = store.export_checkpoint(LINEAGE).unwrap().to_json();
    LogicalCheckpoint::from_json(&predecessor, LINEAGE).unwrap();
    for prefix in [CONSTRUCTOR, MEMBER, OWNER, BUILDER] {
        let index = point(&class_image, prefix);
        let mut damaged = predecessor.clone();
        damaged["points"]
            .as_array_mut()
            .unwrap()
            .push(class_image["points"][index].clone());
        assert_rejected(&damaged, "profile 32 class point in profile 31 transfer");
    }
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
#[test]
fn native_sqlite_consumer_cold_transfer_preserves_symbol_named_class() {
    use pigiron::{sqlite::SqliteStore, vm::initialize_consumer_for_profile};
    use std::{fs, path::PathBuf};

    struct Files(PathBuf);
    impl Drop for Files {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    let files =
        Files(std::env::temp_dir().join(format!("pigiron-class-transfer-{}", std::process::id())));
    fs::create_dir(&files.0).unwrap();
    let source = files.0.join("source.sqlite");
    let destination = files.0.join("destination.sqlite");
    let lineage = "42".repeat(32);
    {
        let store = SqliteStore::open(&source).unwrap();
        let mut group = store.begin(None).unwrap();
        initialize_consumer_for_profile(&mut group, Lineage::new([0x42; 32]), PROFILE).unwrap();
        provision(&mut group);
        publish(group, "saved");
    }
    {
        let checkpoint = SqliteStore::open(&source)
            .unwrap()
            .export_transfer(&lineage)
            .unwrap();
        SqliteStore::open(&destination)
            .unwrap()
            .import_transfer(&checkpoint, &lineage)
            .unwrap();
    }
    let restored = SqliteStore::open(&destination).unwrap();
    run_after_transfer(&restored, Some(Lineage::new([0x42; 32])));
    restored.export_transfer(&lineage).unwrap();
}
