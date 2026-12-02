use pigiron::{
    program_wire::{
        compile_artifact_for_profile, install_for_profile, CompiledArtifact, ScriptProfile,
    },
    store::{MemoryStore, NextHead, Publication, Store, StoreGroup, BINDING_PATTERNS_FORMAT},
    vm::{
        create_binding_pattern_compartment, run_delivery, DeliveryProgress, Endowment,
        FuelAccounting,
    },
};

mod fixture {
    include!("../browser/pattern-fixture.rs");
}

const BUDGET: u64 = 10_000;
const OUT: &str = "function out(n) { emit(new Uint8Array([n])); }";
const EARLIER: &str = "out(8);";
const SETUP_OUTPUT: &[u8] = &[
    21, 22, 16, 17, 11, 12, 31, 32, 26, 27, 21, 22, 51, 52, 46, 47, 41, 42, 71, 72, 66, 67, 61, 62,
];
const SETTLED_OUTPUT: &[u8] = &[
    8, 90, 13, 14, 19, 25, 24, 29, 35, 34, 44, 49, 54, 56, 69, 74, 76,
];
const VERIFIED_OUTPUT: &[u8] = &[27, 37, 57, 77];

fn deliver(group: &mut impl StoreGroup, source: &str, budget: u64) -> FuelAccounting {
    let DeliveryProgress::Quiescent { fuel } = run_delivery(group, 1, source, budget).unwrap()
    else {
        panic!("fixture delivery failed: {source}");
    };
    assert_eq!(fuel.schedule, "pigiron-script-work-8");
    fuel
}

fn publish(group: impl StoreGroup, revision: &str) {
    let result = group.commit(
        NextHead {
            revision: revision.into(),
            format_version: BINDING_PATTERNS_FORMAT.into(),
            consumer: Vec::new(),
        },
        &[],
    );
    assert!(matches!(result, Publication::Committed(_)), "{result:?}");
}

fn outputs(store: &impl Store, revision: &str) -> Vec<u8> {
    let head = store.snapshot().unwrap().unwrap();
    store
        .batch(&head, revision)
        .unwrap()
        .unwrap_or_default()
        .into_iter()
        .map(|effect| {
            assert_eq!(effect.tag, 7);
            let [value] = effect.payload[..] else {
                panic!("expected one byte, got {:?}", effect.payload);
            };
            value
        })
        .collect()
}

fn artifacts() -> [CompiledArtifact; 5] {
    [
        OUT,
        fixture::SETUP,
        EARLIER,
        fixture::SETTLE,
        fixture::VERIFY,
    ]
    .map(|source| compile_artifact_for_profile(source, ScriptProfile::BindingPatterns).unwrap())
}

fn seed(
    store: &impl Store,
    artifacts: &[CompiledArtifact],
    continuous: bool,
    setup_exact: Option<u64>,
) -> (FuelAccounting, Option<FuelAccounting>) {
    let mut group = store.begin(None).unwrap();
    create_binding_pattern_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 7,
        }],
    )
    .unwrap();
    for artifact in artifacts {
        install_for_profile(&mut group, 1, artifact, ScriptProfile::BindingPatterns).unwrap();
    }
    deliver(&mut group, OUT, BUDGET);
    publish(group, "ready");

    let mut group = store.begin(Some("ready")).unwrap();
    if let Some(exact) = setup_exact {
        assert!(matches!(
            run_delivery(&mut group, 1, fixture::SETUP, exact - 1).unwrap(),
            DeliveryProgress::FuelExhausted { .. }
        ));
    }
    let setup = deliver(&mut group, fixture::SETUP, setup_exact.unwrap_or(BUDGET));
    if continuous {
        deliver(&mut group, EARLIER, BUDGET);
        let settlement = deliver(&mut group, fixture::SETTLE, BUDGET);
        deliver(&mut group, fixture::VERIFY, BUDGET);
        publish(group, "continuous");
        let expected = [SETUP_OUTPUT, SETTLED_OUTPUT, VERIFIED_OUTPUT].concat();
        assert_eq!(outputs(store, "continuous"), expected);
        (setup, Some(settlement))
    } else {
        publish(group, "pending");
        assert_eq!(outputs(store, "pending"), SETUP_OUTPUT);
        (setup, None)
    }
}

#[test]
fn memory_retry_matches_uninterrupted_binding_initialization() {
    let artifacts = artifacts();
    let store = MemoryStore::new();
    let (setup_fuel, settlement) = seed(&store, &artifacts, true, None);
    let exact = settlement.unwrap().consumed;
    let cold = MemoryStore::new();
    assert_eq!(
        seed(&cold, &artifacts, false, Some(setup_fuel.consumed))
            .0
            .remaining,
        0
    );
    retry_settlement(&cold, exact);
}

fn retry_settlement(store: &impl Store, exact: u64) {
    let mut retry = store.begin(Some("pending")).unwrap();
    deliver(&mut retry, EARLIER, BUDGET);
    assert!(matches!(
        run_delivery(&mut retry, 1, fixture::SETTLE, exact - 1).unwrap(),
        DeliveryProgress::FuelExhausted { .. }
    ));
    let fuel = deliver(&mut retry, fixture::SETTLE, exact);
    assert_eq!(fuel.consumed, exact);
    assert_eq!(fuel.remaining, 0);
    publish(retry, "settled");
    assert_eq!(outputs(store, "settled"), SETTLED_OUTPUT);

    let mut group = store.begin(Some("settled")).unwrap();
    deliver(&mut group, fixture::VERIFY, BUDGET);
    publish(group, "verified");
    assert_eq!(outputs(store, "verified"), VERIFIED_OUTPUT);
}

#[cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]
#[test]
fn sqlite_reopen_matches_uninterrupted_memory_with_abort_and_retry() {
    use pigiron::sqlite::SqliteStore;
    use std::{fs, path::PathBuf};

    struct Directory(PathBuf);
    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    let path = std::env::temp_dir().join(format!("pigiron-pattern-restart-{}", std::process::id()));
    fs::create_dir(&path).unwrap();
    let temporary = Directory(path);
    let path = temporary.0.join("checkpoint.sqlite");

    let artifacts = artifacts();
    let memory = MemoryStore::new();
    let (setup_fuel, settlement) = seed(&memory, &artifacts, true, None);
    let exact = settlement.unwrap().consumed;

    {
        let sqlite = SqliteStore::open(&path).unwrap();
        assert_eq!(
            seed(&sqlite, &artifacts, false, Some(setup_fuel.consumed))
                .0
                .remaining,
            0
        );
        let pending = sqlite.snapshot().unwrap().unwrap();
        let mut abort = sqlite.begin(Some("pending")).unwrap();
        deliver(&mut abort, EARLIER, BUDGET);
        assert!(matches!(
            run_delivery(&mut abort, 1, fixture::SETTLE, exact - 1).unwrap(),
            DeliveryProgress::FuelExhausted { fuel } if fuel.remaining == 0
        ));
        abort.discard().unwrap();
        assert_eq!(sqlite.snapshot().unwrap().unwrap(), pending);
        assert_eq!(outputs(&sqlite, "pending"), SETUP_OUTPUT);
    }

    let sqlite = SqliteStore::open(&path).unwrap();
    retry_settlement(&sqlite, exact);
}

#[cfg(feature = "browser-cli")]
mod corrupt_checkpoint {
    use super::*;
    use pigiron::store::{transfer::LogicalCheckpoint, StoreErrorKind};
    use serde_json::{json, Value};

    const LINEAGE: &str = "binding-pattern-corruption-test";
    const FRAME: &[u8] = b"script-async-frame/";
    const ITERATOR: &[u8] = b"script-async-binding-iterator/";
    const REFERENCE: &[u8] = b"script-async-binding-reference/";
    const OPERAND: &[u8] = b"script-async-value/";

    fn execution_key(point: &Value) -> Vec<u8> {
        if point[0][0] != 3 {
            return Vec::new();
        }
        serde_json::from_value(point[0][1].clone()).unwrap()
    }

    fn record<'a>(
        image: &'a mut Value,
        prefix: &[u8],
        id: &[u8],
        index: Option<u32>,
    ) -> &'a mut Value {
        let mut key = [prefix, id].concat();
        if let Some(index) = index {
            key.extend_from_slice(&index.to_be_bytes());
        }
        let point = image["points"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|point| execution_key(point) == key)
            .expect("fixture point");
        &mut point[1]
    }

    #[test]
    fn restart_rejects_malformed_pattern_state_and_operands() {
        let store = MemoryStore::new();
        seed(&store, &artifacts(), false, None);
        let image = store.export_checkpoint(LINEAGE).unwrap().to_json();
        let mut ids = Vec::new();
        for point in image["points"].as_array().unwrap() {
            if let Some(id) = execution_key(point).strip_prefix(FRAME) {
                let bytes = point[1].as_array().unwrap();
                assert_eq!(bytes.len(), 117);
                assert_eq!(
                    &bytes[105..],
                    &[0, 0, 0, 1, 0, 0, 0, 2, 0, 0, 0, 1].map(Value::from)
                );
                ids.push(id.to_vec());
            }
        }
        let [open, done, _, _] = ids.as_slice() else {
            panic!("expected four suspended pattern sites");
        };
        let mut layout = image.clone();
        for (id, expected_len) in [(open, 27), (done, 5)] {
            assert_eq!(
                record(&mut layout, ITERATOR, id, Some(1))
                    .as_array()
                    .unwrap()
                    .len(),
                expected_len
            );
            let reference = record(&mut layout, REFERENCE, id, Some(0))
                .as_array()
                .unwrap();
            assert_eq!(reference.len(), 13);
            assert_eq!(reference[4], 0);
        }

        for (case, expected) in [
            ("loop count", "continuation dimensions"),
            ("pattern count", "continuation dimensions"),
            ("reference count", "continuation dimensions"),
            ("state", "offset or done bit"),
            ("done suffix", "offset or done bit"),
            ("order", "offset or done bit"),
            ("iterator kind", "iterator is not an object"),
            ("reference tag", "selected lexical initialization cell"),
            ("reference scope", "selected lexical initialization cell"),
            ("source operand", "unexpected binding operand kind"),
            ("key operand", "unexpected binding operand kind"),
        ] {
            let mut malformed = image.clone();
            match case {
                "loop count" => record(&mut malformed, FRAME, open, None)[108] = json!(0),
                "pattern count" => record(&mut malformed, FRAME, open, None)[112] = json!(1),
                "reference count" => record(&mut malformed, FRAME, open, None)[116] = json!(0),
                "state" => record(&mut malformed, ITERATOR, open, Some(1))[4] = json!(2),
                "done suffix" => record(&mut malformed, ITERATOR, done, Some(1))
                    .as_array_mut()
                    .unwrap()
                    .push(json!(0)),
                "order" => {
                    let old = record(&mut malformed, ITERATOR, open, Some(0)).clone();
                    let new = record(&mut malformed, ITERATOR, open, Some(1));
                    *new = old;
                }
                "iterator kind" => {
                    let bytes = record(&mut malformed, ITERATOR, open, Some(1))
                        .as_array_mut()
                        .unwrap();
                    bytes.splice(5..18, [0, 0, 0, 1, 0].map(Value::from));
                }
                "reference tag" => {
                    let bytes = record(&mut malformed, REFERENCE, open, Some(0))
                        .as_array_mut()
                        .unwrap();
                    bytes.truncate(5);
                    bytes[4] = json!(1);
                }
                "reference scope" => {
                    record(&mut malformed, REFERENCE, open, Some(0))[12] = json!(1)
                }
                "source operand" => *record(&mut malformed, OPERAND, open, Some(2)) = json!([0]),
                "key operand" => *record(&mut malformed, OPERAND, open, Some(3)) = json!([0]),
                _ => unreachable!(),
            }
            let checkpoint = LogicalCheckpoint::from_json(&malformed, LINEAGE).unwrap();
            let store = MemoryStore::from_checkpoint(checkpoint);
            let before = store.snapshot().unwrap().unwrap();
            let mut group = store.begin(Some("pending")).unwrap();
            let error = run_delivery(&mut group, 1, fixture::SETTLE, BUDGET).unwrap_err();
            assert_eq!(error.kind, StoreErrorKind::Corrupt, "{case}: {error}");
            assert!(error.diagnostic.contains(expected), "{case}: {error}");
            group.discard().unwrap();
            assert_eq!(store.snapshot().unwrap().unwrap(), before);
            assert_eq!(outputs(&store, "pending"), SETUP_OUTPUT);
        }
    }
}
