#![forbid(unsafe_code)]
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{MemoryStore, NextHead, Store, StoreGroup, OBJECT_METHODS_FORMAT},
    vm::{create_object_methods_compartment, run_delivery, DeliveryProgress, Endowment},
};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

const BUDGET: u64 = 100_000;
const SETUP: &str = r#"
function out(n) { emit(new Uint8Array([n])); }
let ok, fail;
let gate = new Promise(function(resolve,reject){ ok=resolve; fail=reject; });
let old = {
  get x() { out(this.mark); return 7; },
  set x(value) { out(value + this.mark); },
  show(arg) { out(this.mark + arg); }
};
let fresh = { get x() { return 21; }, set x(v) { out(99); }, show(v) { out(98); } };
let home = { __proto__:old,
  makeArrow() { return () => super.x; },
  async raw() { try { super.x = await gate; } catch(e) { out(e + 1); } },
  async compound() { try { super.x += await gate; } catch(e) { out(e + 2); } },
  async callOld() { try { super.show(await gate); } catch(e) { out(e + 3); } },
  async next() { try { out(super[await gate]); } catch(e) { out(e + 4); } },
  async field() { try { let o = { ['answer']: await gate }; out(o.answer); } catch(e) { out(e + 5); } }
};
let receiver = {mark:3};
let detached = home.makeArrow.call(receiver);
home.raw.call(receiver);
home.compound.call(receiver);
home.callOld.call(receiver);
home.next.call(receiver);
home.field.call(receiver);
"#;
const FULFILL: &str =
    "fresh[5]=23; Object.setPrototypeOf(home, fresh); out(41); out(detached()); ok(5);";
const REJECT: &str = "Object.setPrototypeOf(home, fresh); out(42); fail(10);";

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let path = std::env::temp_dir().join(format!(
                "pigiron-methods-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => panic!("{e}"),
            }
        }
    }
    fn open(&self) -> SqliteStore {
        SqliteStore::open(self.0.join("vat.sqlite")).unwrap()
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn publish(mut group: impl StoreGroup, source: &str, budget: u64, revision: &str) -> u64 {
    let progress = run_delivery(&mut group, 1, source, budget).unwrap();
    let DeliveryProgress::Quiescent { fuel } = progress else {
        panic!("{progress:?}");
    };
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version: OBJECT_METHODS_FORMAT.into(),
                consumer: vec![]
            },
            &[]
        ),
        pigiron::store::Publication::Committed(_)
    ));
    fuel.consumed
}

fn seed(store: &impl Store) -> u64 {
    let mut group = store.begin(None).unwrap();
    create_object_methods_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 17,
        }],
    )
    .unwrap();
    for source in [SETUP, FULFILL, REJECT] {
        let code = compile_artifact_for_profile(source, ScriptProfile::ObjectMethods).unwrap();
        install_for_profile(&mut group, 1, &code, ScriptProfile::ObjectMethods).unwrap();
    }
    publish(group, SETUP, BUDGET, "sleep")
}

fn outputs(store: &impl Store, revision: &str) -> Vec<u8> {
    let head = store.snapshot().unwrap().unwrap();
    store
        .batch(&head, revision)
        .unwrap()
        .unwrap()
        .iter()
        .map(|record| {
            assert_eq!(record.tag, 17);
            let [n] = record.payload.as_slice() else {
                panic!("invalid notification");
            };
            *n
        })
        .collect()
}

#[test]
fn native_quiescent_method_activations_preserve_each_reference_and_exact_retry() {
    for (finish, expected) in [
        (FULFILL, &[41, 21, 8, 15, 8, 23, 5][..]),
        (REJECT, &[42, 11, 12, 13, 14, 15][..]),
    ] {
        let memory = MemoryStore::new();
        let setup_cost = seed(&memory);
        assert_eq!(outputs(&memory, "sleep"), [3]);
        let exact = publish(
            memory.begin(Some("sleep")).unwrap(),
            finish,
            BUDGET,
            "finished",
        );
        assert_eq!(outputs(&memory, "finished"), expected);

        let scratch = Scratch::new();
        assert_eq!(seed(&scratch.open()), setup_cost);
        let before = scratch.open().snapshot().unwrap().unwrap();
        assert_eq!(outputs(&scratch.open(), "sleep"), [3]);
        {
            let db = scratch.open();
            let mut group = db.begin(Some("sleep")).unwrap();
            assert!(matches!(
                run_delivery(&mut group, 1, finish, exact - 1).unwrap(),
                DeliveryProgress::FuelExhausted { .. }
            ));
            group.discard().unwrap();
        }
        let db = scratch.open();
        assert_eq!(db.snapshot().unwrap().unwrap(), before);
        assert!(db.batch(&before, "finished").unwrap().is_none());
        assert_eq!(
            publish(db.begin(Some("sleep")).unwrap(), finish, exact, "finished"),
            exact
        );
        assert_eq!(outputs(&scratch.open(), "finished"), expected);
    }
}

#[cfg(feature = "browser-cli")]
#[test]
fn imported_method_and_arrow_homes_agree_with_verified_function_entries() {
    use pigiron::store::{transfer::LogicalCheckpoint, StoreErrorKind};
    use serde_json::{json, Value};

    fn bytes(v: &Value) -> Vec<u8> {
        serde_json::from_value(v.clone()).unwrap()
    }
    fn mutate(image: &Value, f: impl FnOnce(&mut Vec<Value>)) {
        let mut copy = image.clone();
        f(copy["points"].as_array_mut().unwrap());
        let error = LogicalCheckpoint::from_json(&copy, "methods")
            .err()
            .expect("invalid method image accepted");
        assert_eq!(error.kind, StoreErrorKind::Corrupt);
    }

    let warm = MemoryStore::new();
    seed(&warm);
    let image = warm.export_checkpoint("methods").unwrap().to_json();
    let cold =
        MemoryStore::from_checkpoint(LogicalCheckpoint::from_json(&image, "methods").unwrap());
    assert_eq!(
        publish(
            cold.begin(Some("sleep")).unwrap(),
            FULFILL,
            BUDGET,
            "finished"
        ),
        publish(
            warm.begin(Some("sleep")).unwrap(),
            FULFILL,
            BUDGET,
            "finished"
        )
    );
    assert_eq!(outputs(&cold, "finished"), [41, 21, 8, 15, 8, 23, 5]);

    let points = image["points"].as_array().unwrap();
    let homes = points
        .iter()
        .enumerate()
        .filter_map(|(i, row)| {
            let k = bytes(&row[0][1]);
            let id = k.strip_prefix(b"script-method-home/")?;
            let brand_key = [&[1][..], id].concat();
            let brand = points
                .iter()
                .position(|record| record[0][0] == 1 && bytes(&record[0][1]) == brand_key)
                .unwrap();
            Some((i, brand, bytes(&points[brand][1])))
        })
        .collect::<Vec<_>>();
    assert!(homes.iter().any(|(_, _, brand)| brand == &[4]));
    assert!(homes.iter().any(|(_, _, brand)| brand == &[16]));
    for (home, brand, tag) in homes {
        mutate(&image, |rows| {
            rows.remove(home);
        });
        mutate(&image, |rows| rows[home][1] = json!([]));
        mutate(&image, |rows| rows[home][1] = json!(u64::MAX.to_be_bytes()));
        let id = bytes(&points[brand][0][1])[1..].to_vec();
        mutate(&image, |rows| rows[home][1] = json!(id));
        mutate(&image, |rows| {
            rows[brand][1] = if tag == [16] { json!([4]) } else { json!([16]) }
        });
        mutate(&image, |rows| {
            let marker = [&[15][..], &id].concat();
            rows.push(json!([[1, marker], [1]]))
        });
    }
}
