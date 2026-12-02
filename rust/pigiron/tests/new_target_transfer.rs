#![forbid(unsafe_code)]
#![cfg(feature = "browser-cli")]

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    store::{
        transfer::LogicalCheckpoint, MemoryStore, NextHead, Publication, Space, Store,
        StoreErrorKind, StoreGroup,
    },
    vm::{
        admit_guest_compartment, create_new_target_compartment, initialize_consumer_for_profile,
        open_consumer, run_delivery, DeliveryProgress, Endowment, Lineage,
    },
};
use serde_json::{json, Value};

const PROFILE: ScriptProfile = ScriptProfile::NewTarget;
const ENROLLMENT: Lineage = Lineage::new([33; 32]);
const TARGET: &[u8] = b"script-arrow-new-target/";
const GRANT: &[u8] = b"admit-guest:";
const HOME: &str = "
    function F() { return () => new.target; }
    const ordinary = {};
    const plain = () => 17;
    const target = new F();
    const empty = F();
    F.arrow = target;
    ({ F, ordinary, plain, target, empty });
";
const PEER: &str = "
    let denied = false;
    try { evaluateHome(); } catch (error) { denied = error instanceof SyntaxError; }
    out(new Uint8Array([shared.target() === shared.F && shared.F.arrow === shared.target, shared.empty() === undefined,
        shared.plain(), denied]));
";
const BOOT: &str = "
    var home = new Compartment();
    var peer = new Compartment({out});
";

fn transmit() -> String {
    format!(
        "peer.globalThis.shared = home.evaluate({HOME:?});
         var homeSource = {HOME:?};
         peer.globalThis.evaluateHome = () => peer.evaluate(homeSource);"
    )
}

fn use_capture() -> String {
    format!("peer.evaluate({PEER:?});")
}

fn publish(group: impl StoreGroup, revision: &str) {
    let format_version = group.checkpoint_format().into();
    let result = group.commit(
        NextHead {
            revision: revision.into(),
            format_version,
            consumer: vec![],
        },
        &[],
    );
    assert!(matches!(result, Publication::Committed(_)), "{result:?}");
}

fn run(group: &mut impl StoreGroup, source: &str) {
    let result = run_delivery(group, 1, source, 100_000).unwrap();
    assert!(
        matches!(result, DeliveryProgress::Quiescent { .. }),
        "{result:?}"
    );
}

fn provision(group: &mut impl StoreGroup, consumer: bool) {
    if consumer {
        initialize_consumer_for_profile(group, ENROLLMENT, PROFILE).unwrap();
    }
    create_new_target_compartment(
        group,
        1,
        &[Endowment {
            name: "out".into(),
            tag: 33,
        }],
    )
    .unwrap();
    for source in [BOOT, &transmit(), &use_capture()] {
        install_for_profile(
            group,
            1,
            &compile_artifact_for_profile(source, PROFILE).unwrap(),
            PROFILE,
        )
        .unwrap();
    }
    run(group, BOOT);
    for (name, source) in [("home", HOME), ("peer", PEER)] {
        admit_guest_compartment(
            group,
            1,
            name,
            &compile_artifact_for_profile(source, PROFILE).unwrap(),
        )
        .unwrap();
    }
    run(group, &transmit());
}

fn image(consumer: bool, lineage: &str) -> Value {
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    provision(&mut group, consumer);
    publish(group, "saved");
    store.export_checkpoint(lineage).unwrap().to_json()
}

fn key(row: &Value) -> Vec<u8> {
    serde_json::from_value(row[0][1].clone()).unwrap()
}

fn bytes(row: &Value) -> Vec<u8> {
    serde_json::from_value(row[1].clone()).unwrap()
}

fn find(rows: &[Value], prefix: &[u8]) -> usize {
    rows.iter()
        .position(|row| key(row).starts_with(prefix))
        .unwrap()
}

fn reject(image: &Value, lineage: &str, reason: &str) {
    let error = LogicalCheckpoint::from_json(image, lineage)
        .err()
        .unwrap_or_else(|| panic!("accepted {reason}"));
    assert_eq!(error.kind, StoreErrorKind::Corrupt, "{reason}: {error}");
}

#[test]
fn transfer_checks_companion_ownership_constructor_role_and_defining_grant() {
    for consumer in [false, true] {
        let lineage = "21".repeat(32);
        let valid = image(consumer, &lineage);
        let original = valid["points"].as_array().unwrap();
        let target = find(original, TARGET);
        let target_key = key(&original[target]);
        let target_id = &target_key[TARGET.len()..];
        let closure = find(original, &[b"script-closure/", target_id].concat());
        let code = &bytes(&original[closure])[..32];
        let grant = original
            .iter()
            .position(|row| key(row).starts_with(GRANT) && bytes(row) == code)
            .unwrap();

        for (index, reason) in [(target, "missing point"), (grant, "missing defining grant")] {
            let mut damaged = valid.clone();
            damaged["points"].as_array_mut().unwrap().remove(index);
            reject(&damaged, &lineage, reason);
        }

        for (value, reason) in [
            (json!([]), "empty"),
            (json!([0, 0]), "trailing bytes"),
            (json!([1]), "wrong Value tag"),
            (json!([6, 0, 0, 0, 0, 0, 0, 0, 0]), "zero ObjectId"),
            (
                json!([6, 255, 255, 255, 255, 255, 255, 255, 255]),
                "stale ObjectId",
            ),
            (
                json!([&[6u8][..], target_id].concat()),
                "nonconstructible arrow target",
            ),
            (json!(vec![0; 131]), "oversized record"),
        ] {
            let mut damaged = valid.clone();
            damaged["points"][target][1] = value;
            reject(&damaged, &lineage, reason);
        }
        let other_closure = original
            .iter()
            .filter_map(|row| {
                key(row)
                    .strip_prefix(b"script-closure/")
                    .map(<[u8]>::to_vec)
            })
            .find(|id| !original.iter().any(|row| key(row) == [TARGET, id].concat()))
            .unwrap();
        for (replacement, reason) in [
            ([target_key.as_slice(), &[0]].concat(), "key suffix"),
            ([TARGET, &[0; 8]].concat(), "zero owner"),
            ([TARGET, &[255; 8]].concat(), "missing owner"),
            ([TARGET, &other_closure].concat(), "unflagged owner"),
            (target_key, "duplicate"),
        ] {
            let mut damaged = valid.clone();
            let mut extra = original[target].clone();
            extra[0][1] = json!(replacement);
            damaged["points"].as_array_mut().unwrap().push(extra);
            reject(&damaged, &lineage, reason);
        }
        let mut damaged = valid.clone();
        damaged["points"][target][0][0] = json!(Space::Heap as u8);
        reject(&damaged, &lineage, "wrong namespace");

        let mut predecessor = valid.clone();
        let older = if consumer {
            "32+consumer-invoke-1"
        } else {
            "32"
        };
        predecessor["head"]["formatVersion"] = json!(older);
        for history in predecessor["history"].as_array_mut().unwrap() {
            history["head"]["formatVersion"] = json!(older);
        }
        reject(&predecessor, &lineage, "predecessor format");
    }
}

#[test]
fn exact_transfer_preserves_cross_compartment_invocation_without_new_roots() {
    let lineage = "21".repeat(32);
    for consumer in [false, true] {
        let valid = image(consumer, &lineage);
        let restored =
            MemoryStore::from_checkpoint(LogicalCheckpoint::from_json(&valid, &lineage).unwrap());
        assert_eq!(
            restored.export_checkpoint(&lineage).unwrap().to_json(),
            valid
        );
        let head = restored.snapshot().unwrap().unwrap();
        let mut group = if consumer {
            open_consumer(&restored, &head, ENROLLMENT).unwrap()
        } else {
            restored.begin(Some(&head.revision)).unwrap()
        };
        run(&mut group, &use_capture());
        publish(group, "checked");
        let head = restored.snapshot().unwrap().unwrap();
        let batch = restored.batch(&head, "checked").unwrap().unwrap();
        assert_eq!(batch.len(), 1);
        assert_eq!(batch[0].payload, [1, 1, 17, 1]);
    }
}

#[test]
fn predecessor_rejects_the_capture_namespace_even_without_profile_33_code() {
    let lineage = "21".repeat(32);
    for consumer in [false, true] {
        let old = MemoryStore::new();
        let mut group = old.begin(None).unwrap();
        if consumer {
            initialize_consumer_for_profile(&mut group, ENROLLMENT, ScriptProfile::BaseClasses)
                .unwrap();
        }
        let profile = ScriptProfile::BaseClasses;
        pigiron::vm::create_base_classes_compartment(&mut group, 1, &[]).unwrap();
        let source = "var old = () => 0;";
        let artifact = compile_artifact_for_profile(source, profile).unwrap();
        install_for_profile(&mut group, 1, &artifact, profile).unwrap();
        run(&mut group, source);
        publish(group, "old");
        let mut predecessor = old.export_checkpoint(&lineage).unwrap().to_json();
        LogicalCheckpoint::from_json(&predecessor, &lineage).unwrap();
        let rows = predecessor["points"].as_array_mut().unwrap();
        let closure_prefix = b"script-closure/";
        let owner = key(&rows[find(rows, closure_prefix)]);
        let capture = [TARGET, &owner[closure_prefix.len()..]].concat();
        rows.push(json!([[Space::Execution as u8, capture], [0]]));
        reject(&predecessor, &lineage, "unregistered predecessor companion");
    }
}
