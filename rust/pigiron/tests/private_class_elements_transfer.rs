//! Native logical checkpoint validation for lexical private class state.
#![cfg(feature = "browser-cli")]

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{
        transfer::LogicalCheckpoint, MemoryStore, NextHead, Publication, Store, StoreErrorKind,
        StoreGroup,
    },
    vm::{
        create_private_class_elements_compartment, initialize_consumer_for_profile, run_delivery,
        DeliveryProgress, Endowment, Lineage,
    },
};
use serde_json::{json, Value};

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
#[path = "support/cold.rs"]
#[allow(dead_code)]
mod cold;

const PROFILE: ScriptProfile = ScriptProfile::PrivateClassElements;
const SCOPE: &[u8] = b"script-private-class-scope/";
const METHOD: &[u8] = b"script-private-class-method/";
const ELEMENT: &[u8] = b"script-private-element/";

const PARK: &str = "
    let waiting, probe, recovered, abandoned, receiver;
    class Parent { constructor() { return Map; } }
    class C extends Parent {
        constructor() { receiver = () => this; super(); }
        #a = undefined;
        #b = 41;
        #read() { return this.#b; }
        get #x() { return this.#read(); }
        static #s() { return 1; }
        static read(o) { return o.#x + this.#s(); }
    }
    new C();
    try {
        class Lost {
            #m() {}
            [(abandoned = o => #m in o, 'saved')]() {}
            [(() => { throw 9; })()]() {}
            #later() {}
        }
    } catch (e) { if (e !== 9) throw e; }
    function* make() {
        return class {
            get #m() { return 11; }
            [(probe = o => #m in o, yield 0)] = 5;
            set #m(v) {}
            run() { return this.#m; }
        };
    }
    waiting = make(); waiting.next();
";
const RESUME: &str = "
    if (probe(Map) || abandoned(Map)) throw 4;
    const D = waiting.next('late').value;
    recovered = new D();
    if (!probe(recovered) || recovered.late !== 5 || recovered.run() !== 11
        || C.read(Map) !== 42) throw 7;
    out(new Uint8Array([78]));
";

fn seed(retained: bool) -> (String, Value) {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    if retained {
        initialize_consumer_for_profile(&mut group, Lineage::new([38; 32]), PROFILE).unwrap();
    }
    create_private_class_elements_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: 38,
        }],
    )
    .unwrap();
    for source in [PARK, RESUME] {
        let program = compile_artifact_for_profile(source, PROFILE).unwrap();
        install_for_profile(&mut group, 1, &program, PROFILE).unwrap();
    }
    assert!(matches!(
        run_delivery(&mut group, 1, PARK, 1_000_000).unwrap(),
        DeliveryProgress::Quiescent { .. }
    ));
    let format = group.checkpoint_format().to_owned();
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "park".into(),
                format_version: format,
                consumer: vec![]
            },
            &[]
        ),
        Publication::Committed(_)
    ));
    let lineage = if retained {
        "26".repeat(32)
    } else {
        "bare".into()
    };
    let image = store.export_checkpoint(&lineage).unwrap().to_json();
    (lineage, image)
}

fn family(image: &Value, prefix: &[u8]) -> Vec<usize> {
    image["points"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .filter_map(|(i, point)| {
            let bytes: Vec<u8> = serde_json::from_value(point[0][1].clone()).unwrap();
            bytes.starts_with(prefix).then_some(i)
        })
        .collect()
}

#[test]
fn both_tuples_retain_a_shared_native_brand_and_a_parked_private_accessor() {
    for retained in [false, true] {
        let (lineage, image) = seed(retained);
        assert_eq!(family(&image, SCOPE).len(), 3);
        assert_eq!(family(&image, METHOD).len(), 5);
        let cp = LogicalCheckpoint::from_json(&image, &lineage).unwrap();
        #[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
        let cp = if retained {
            let fixture = cold::Fixture::new();
            let store = pigiron::sqlite::SqliteStore::open(fixture.path()).unwrap();
            store.import_transfer(&cp, &lineage).unwrap();
            let exported = store.export_transfer(&lineage).unwrap();
            assert_eq!(exported.to_json(), image);
            exported
        } else {
            cp
        };
        let restored = MemoryStore::from_checkpoint(cp);
        let head = restored.snapshot().unwrap().unwrap();
        let mut group = if retained {
            pigiron::vm::open_consumer(&restored, &head, Lineage::new([38; 32])).unwrap()
        } else {
            restored.begin(Some(&head.revision)).unwrap()
        };
        let observed = run_delivery(&mut group, 1, RESUME, 1_000_000).unwrap();
        assert!(
            matches!(observed, DeliveryProgress::Quiescent { .. }),
            "{observed:?}"
        );
        let next = NextHead {
            revision: "resumed".into(),
            format_version: head.format_version.clone(),
            consumer: vec![],
        };
        assert!(matches!(group.commit(next, &[]), Publication::Committed(_)));
        let settled = restored.snapshot().unwrap().unwrap();
        let outputs = restored.batch(&settled, "resumed").unwrap().unwrap();
        assert_eq!(outputs.len(), 1);
        assert_eq!(outputs[0].payload, [78]);
        let image = restored.export_checkpoint(&lineage).unwrap().to_json();
        assert_eq!(family(&image, SCOPE).len(), 3);
        LogicalCheckpoint::from_json(&image, &lineage).unwrap();
    }
}

fn point_bytes(image: &Value, index: usize) -> Vec<u8> {
    serde_json::from_value(image["points"][index][0][1].clone()).unwrap()
}

fn removed(image: &Value, index: usize) -> Value {
    let mut copy = image.clone();
    copy["points"].as_array_mut().unwrap().remove(index);
    copy
}

#[test]
fn transfer_rejects_missing_owners_method_halves_tags_and_nonprefix_fields() {
    let (lineage, image) = seed(true);
    let reject = |image: &Value| match LogicalCheckpoint::from_json(image, &lineage) {
        Err(err) => assert_eq!(err.kind, StoreErrorKind::Corrupt, "{err:?}"),
        Ok(_) => panic!("accepted a damaged private class transfer"),
    };
    for index in family(&image, SCOPE)
        .into_iter()
        .chain(family(&image, METHOD))
    {
        reject(&removed(&image, index));
        let mut wrong_space = image.clone();
        wrong_space["points"][index][0][0] = json!(2);
        reject(&wrong_space);
    }
    let abandoned = family(&image, SCOPE)
        .into_iter()
        .find(|&i| image["points"][i][1][11] == json!(2))
        .unwrap();
    let mut wrong_progress = image.clone();
    wrong_progress["points"][abandoned][1][11] = json!(1);
    reject(&wrong_progress);

    let indices = family(&image, ELEMENT);
    assert_eq!(indices.len(), 5);
    let native = indices
        .iter()
        .copied()
        .find(|&i| point_bytes(&image, i)[ELEMENT.len() + 2] == 7)
        .unwrap();
    for &index in &indices {
        let k = point_bytes(&image, index);
        let ordinal = u32::from_be_bytes(k[k.len() - 4..].try_into().unwrap());
        // The last instance field can legitimately be absent after an abrupt initializer.
        if ordinal != 1 {
            reject(&removed(&image, index));
        }
        let mut bad = image.clone();
        bad["points"][index][1] = json!([0, 0, 0]);
        reject(&bad);
    }
    // Native Map has a compact canonical encoding; the manifest alias has the same meaning.
    let key = point_bytes(&image, native);
    assert_eq!(&key[ELEMENT.len()..ELEMENT.len() + 4], &[0, 2, 7, 1]);
    let alias = [ELEMENT, &[0, 5, 7, 17], b"Map", &key[ELEMENT.len() + 4..]].concat();
    let mut forged = image.clone();
    forged["points"][native][0][1] = json!(alias);
    reject(&forged);

    let mut image_unknown = image.clone();
    image_unknown["points"]
        .as_array_mut()
        .unwrap()
        .push(json!([[3, b"script-private-class-forged/".to_vec()], [0]]));
    reject(&image_unknown);
}

#[test]
fn older_checkpoints_reject_each_private_namespace() {
    let store = MemoryStore::new();
    let mut g = store.begin(None).unwrap();
    pigiron::vm::create_public_class_elements_compartment(&mut g, 1, &[]).unwrap();
    let head = NextHead {
        revision: "old".into(),
        format_version: g.checkpoint_format().into(),
        consumer: vec![],
    };
    assert!(matches!(g.commit(head, &[]), Publication::Committed(_)));
    let old = store.export_checkpoint("bare").unwrap().to_json();
    let (_, current) = seed(false);
    for prefix in [SCOPE, METHOD, ELEMENT] {
        let i = family(&current, prefix)[0];
        let mut candidate = old.clone();
        candidate["points"]
            .as_array_mut()
            .unwrap()
            .push(current["points"][i].clone());
        assert!(LogicalCheckpoint::from_json(&candidate, "bare").is_err());
    }
}

#[test]
fn an_internal_derived_scope_cannot_be_a_private_receiver_or_field_value() {
    let (lineage, image) = seed(false);
    let derived = image["points"]
        .as_array()
        .unwrap()
        .iter()
        .find(|point| {
            point[0][0] == json!(1) && point[1] == json!([0x1c]) && point[0][1][0] == json!(1)
        })
        .unwrap();
    let object_key: Vec<u8> = serde_json::from_value(derived[0][1].clone()).unwrap();
    assert_eq!(object_key.len(), 9);
    let field = family(&image, ELEMENT)
        .into_iter()
        .find(|&index| image["points"][index][1] == json!([0, 0]))
        .unwrap();
    let mut bad_value = image.clone();
    bad_value["points"][field][1] = json!([[0, 6].as_slice(), &object_key[1..]].concat());
    let original = point_bytes(&image, field);
    let mut bad_receiver = image.clone();
    let suffix = &original[original.len() - 12..];
    bad_receiver["points"][field][0][1] =
        json!([ELEMENT, &[0, 9, 6], &object_key[1..], suffix].concat());
    for candidate in [bad_value, bad_receiver] {
        let result = LogicalCheckpoint::from_json(&candidate, &lineage);
        assert!(
            matches!(result,Err(ref err) if err.kind==StoreErrorKind::Corrupt && err.diagnostic.contains("private guest object"))
        );
    }
}
