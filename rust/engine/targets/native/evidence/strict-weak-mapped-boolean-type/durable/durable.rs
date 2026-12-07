//! Disposable public Endo / SQLite witness for a retained mapped Boolean closure.
#![cfg(feature = "native-delivery")]
#![forbid(unsafe_code)]

use endo::ironhorse_delivery::{DeliveryMachine, Error, Limits, Program};
use ironhorse_compile::{aot_producer::envelope, compile_atoms_units_with_meter, Goal, ParseMeter};
use ironhorse_snapshot::{
    publication::{PublicationHead, PublicationSnapshot},
    store::StoreError,
    SnapshotError,
};
use ironhorse_store_sqlite::SqliteHeapStore;
use ironhorse_vm::aot::{
    combined_source_digest, compiled_combined_metadata, ChildCatalogArtifact, ChildCatalogVersion,
    ChildGrant, ColdVerificationBudget, NativeChildCatalog, SourceBinding, VerifiedCombinedScript,
    COMBINED_PROFILE, MAPPED_SCRIPT_CONTEXT, TRUSTED_SCRIPT_CONTEXT,
};
use ironhorse_vm::sha256::{hex, Sha256};
use serde_json::json;
use std::{
    env, fs,
    path::{Path, PathBuf},
};

const CANDIDATE: &str = r#"
globalThis.counter = 40;
(() => {
    const flag = false;
    const inverted = !flag;
    globalThis.counter = globalThis.counter + (inverted ? 1 : 100);
    emit(new Uint8Array([globalThis.counter, typeof flag === "boolean" ? 7 : 0]));
});
"#;
const LEGACY: &str = r#"
globalThis.counter = 40;
(() => {
    const flag = 1 === 2;
    globalThis.counter = globalThis.counter + (flag === true ? 100 : 1);
    emit(new Uint8Array([globalThis.counter, flag === (1 === 2) ? 7 : 0]));
});
"#;
const SEED: &str = "globalThis.kept = new Map([[1, {}]]); globalThis.child = new Compartment({ __options__: true, globals: { emit } });";
const POINT: &str = "bump(); emit(new Uint8Array([2]));";
const FUEL: u64 = 1_000_000;
const TAG: u32 = 7;

struct Atom {
    units: Vec<u16>,
    wire: Vec<u8>,
}

impl Atom {
    fn compile(source: &str, context: u16, trial: bool) -> Self {
        let units: Vec<_> = source.encode_utf16().collect();
        let (code, symbols) =
            compile_atoms_units_with_meter(&units, Goal::Script, true, ParseMeter::new()).unwrap();
        let (profile, digest, metadata) = if trial {
            let instructions = ironhorse_vm::disassemble(&code);
            for expected in [
                ironhorse_vm::Opcode::XS_CODE_FALSE,
                ironhorse_vm::Opcode::XS_CODE_NOT,
                ironhorse_vm::Opcode::XS_CODE_TYPEOF,
            ] {
                assert!(
                    instructions
                        .iter()
                        .any(|(pc, _)| code[*pc] == expected as u8),
                    "{expected:?}"
                );
            }
            trial_metadata(&units, &code, &symbols)
        } else {
            (
                COMBINED_PROFILE,
                combined_source_digest(context, &units).unwrap(),
                compiled_combined_metadata(&code, &symbols).unwrap(),
            )
        };
        let wire = envelope(profile, digest, &code, &symbols, &metadata);
        Self { units, wire }
    }

    fn write(&self, directory: &Path, name: &str) {
        fs::write(directory.join(format!("{name}.aot")), &self.wire).unwrap();
        let units: Vec<_> = self
            .units
            .iter()
            .flat_map(|unit| unit.to_le_bytes())
            .collect();
        fs::write(directory.join(format!("{name}.units")), units).unwrap();
    }

    fn read(directory: &Path, name: &str) -> Self {
        let wire = fs::read(directory.join(format!("{name}.aot"))).unwrap();
        let raw = fs::read(directory.join(format!("{name}.units"))).unwrap();
        assert_eq!(raw.len() % 2, 0);
        let units = raw
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        Self { units, wire }
    }

    fn binding(&self, context: u16) -> SourceBinding<'_> {
        let mut hash = Sha256::new();
        hash.update(&self.wire);
        SourceBinding {
            artifact_id: hash.finalize(),
            context,
            entry: 0,
            source: &self.units,
        }
    }
}

// The historical reader binary is built from this source at the stock pin.
// Only the disposable observer build replaces these two stubs.
fn trial_metadata(_: &[u16], _: &[u8], _: &[u8]) -> (u16, [u8; 32], Vec<u8>) {
    panic!("historical producer has no trial mode")
}

fn trial_catalog(
    _: &[ChildCatalogArtifact<'_>],
    _: &[ChildGrant],
    _: &mut ColdVerificationBudget,
) -> NativeChildCatalog {
    panic!("historical reader has no trial mode")
}

fn produce(directory: &Path, trial: bool) {
    let source = if trial { CANDIDATE } else { LEGACY };
    let install = format!(
        "globalThis.bump = child.evaluate({}); emit(new Uint8Array([1]));",
        serde_json::to_string(source).unwrap()
    );
    for (name, code) in [("seed", SEED), ("install", &install), ("point", POINT)] {
        Atom::compile(code, TRUSTED_SCRIPT_CONTEXT, false).write(directory, name);
    }
    let mapped = Atom::compile(source, MAPPED_SCRIPT_CONTEXT, trial);
    if trial {
        assert!(matches!(
            VerifiedCombinedScript::verify(&mapped.wire),
            Err(ironhorse_vm::aot::Refusal::Incompatible)
        ));
    }
    let id = mapped.binding(MAPPED_SCRIPT_CONTEXT).artifact_id;
    mapped.write(directory, "mapped");
    println!("DURABLE {}", json!({"artifact":hex(&id)}));
}

fn program(directory: &Path, trial: bool) -> Program {
    let mapped = Atom::read(directory, "mapped");
    let id = mapped.binding(MAPPED_SCRIPT_CONTEXT).artifact_id;
    let inputs = &[ChildCatalogArtifact {
        wire: &mapped.wire,
        binding: mapped.binding(MAPPED_SCRIPT_CONTEXT),
    }];
    let grants = &[ChildGrant {
        artifact_id: id,
        child: 1,
    }];
    let mut budget = ColdVerificationBudget::default();
    let catalog = if trial {
        trial_catalog(inputs, grants, &mut budget)
    } else {
        NativeChildCatalog::new_combined_versioned_with_budget(
            ChildCatalogVersion::V2,
            inputs,
            grants,
            &mut budget,
        )
        .unwrap()
    };
    let mut authorize = |name| {
        let atom = Atom::read(directory, name);
        budget
            .verify_combined_script(&atom.wire)
            .unwrap()
            .authorize_root(&atom.binding(TRUSTED_SCRIPT_CONTEXT), &atom.units)
            .unwrap()
            .to_owned_entry()
    };
    let seed = authorize("seed");
    let entries = ["install", "point"]
        .into_iter()
        .map(|name| (name, authorize(name)))
        .collect();
    Program::authorized_child_allocator_collection(entries, TAG, catalog, seed).unwrap()
}

type Machine = DeliveryMachine<SqliteHeapStore>;

fn effects(snapshot: &PublicationSnapshot) -> Vec<Vec<u8>> {
    snapshot
        .pending
        .iter()
        .flat_map(|batch| {
            batch.effects.iter().map(|effect| {
                assert_eq!(effect.tag, TAG);
                effect.bytes.clone()
            })
        })
        .collect()
}

fn publish(machine: &mut Machine, frontier: u64) -> PublicationSnapshot {
    let before = machine.committed().unwrap();
    let id = [u8::try_from(frontier).unwrap(); 16];
    machine.publish(id, b"Boolean closure trial").unwrap();
    let after = machine.committed().unwrap();
    assert_eq!(after.frontier, frontier);
    let proof = after.last_proof.unwrap();
    assert_eq!(
        (proof.id, proof.expected, proof.committed),
        (id, before.head, after.head)
    );
    let (batch, prefix) = after.pending.split_last().unwrap();
    assert_eq!(prefix, before.pending);
    assert_eq!(batch.proof, proof);
    after
}

fn head(head: PublicationHead) -> serde_json::Value {
    json!({"heap":hex::encode(head.heap.0), "revision":head.revision})
}

fn report(snapshot: &PublicationSnapshot, data: serde_json::Value) {
    let proof = snapshot.last_proof.unwrap();
    let batch = snapshot.pending.last().unwrap();
    let occurrences = batch
        .effects
        .iter()
        .enumerate()
        .map(|(i, _)| {
            assert_eq!(batch.occurrence_id(i), Some((snapshot.head.heap, i)));
            i
        })
        .collect::<Vec<_>>();
    println!(
        "DURABLE {}",
        json!({
            "frontier": snapshot.frontier, "profile": hex(&snapshot.profile),
            "head": head(snapshot.head), "proof": {
            "id": hex::encode(proof.id), "expected":head(proof.expected),
            "committed":head(proof.committed), "transition":hex(&proof.transition_digest),
        }, "effects": effects(snapshot),
            "occurrences": occurrences, "result": data,
        })
    );
}

#[test]
fn boolean_type_durable_worker() {
    let stage = env::var("IH_BOOLEAN_DURABLE_STAGE").unwrap();
    let directory = PathBuf::from(env::var_os("IH_BOOLEAN_DURABLE_PACKET").unwrap());
    let trial = env::var("IH_BOOLEAN_DURABLE_PROFILE").as_deref() == Ok("trial");
    if stage == "produce" {
        produce(&directory, trial);
        return;
    }
    if stage == "historical-wire" {
        let atom = Atom::read(&directory, "mapped");
        assert!(matches!(
            VerifiedCombinedScript::verify(&atom.wire),
            Err(ironhorse_vm::aot::Refusal::Incompatible)
        ));
        println!("DURABLE {}", json!({"wire":"Incompatible"}));
        return;
    }
    let db = PathBuf::from(env::var_os("IH_BOOLEAN_DURABLE_DB").unwrap());
    let program = program(&directory, trial);
    let limits = Limits::default();
    let profile = program.profile_for(limits);
    if stage == "wrong-store" {
        let original = fs::read(&db).unwrap();
        assert!(matches!(
            SqliteHeapStore::open_allocator_collection_publication(&db, profile),
            Err(StoreError::Snapshot(
                SnapshotError::SignatureMismatch { .. }
            ))
        ));
        assert_eq!(fs::read(&db).unwrap(), original);
        println!(
            "DURABLE {}",
            json!({"store":"SignatureMismatch","profile":hex(&profile)})
        );
        return;
    }
    if stage == "wrong-adapter" {
        let original = fs::read(&db).unwrap();
        let claimed = env::var("IH_BOOLEAN_DURABLE_STORE_PROFILE").unwrap();
        let actual =
            std::array::from_fn(|i| u8::from_str_radix(&claimed[i * 2..i * 2 + 2], 16).unwrap());
        let store = SqliteHeapStore::open_allocator_collection_publication(&db, actual).unwrap();
        assert!(matches!(
            DeliveryMachine::resume_indexed(store, program, limits),
            Err(Error::Store(StoreError::Unsupported(
                "incompatible native publication open mode"
            )))
        ));
        assert_eq!(fs::read(&db).unwrap(), original);
        println!(
            "DURABLE {}",
            json!({"adapter":"incompatible native publication open mode"})
        );
        return;
    }
    let mut machine = if stage == "install" {
        let store = SqliteHeapStore::create_allocator_collection_publication(&db, profile).unwrap();
        DeliveryMachine::create_indexed(store, program, limits, b"quiet seed").unwrap()
    } else {
        let store = SqliteHeapStore::open_allocator_collection_publication(&db, profile).unwrap();
        DeliveryMachine::resume_indexed(store, program, limits).unwrap()
    };
    let before = machine.committed().unwrap();
    match stage.as_str() {
        "install" => {
            assert_eq!(before.frontier, 0);
            let receipt = machine.deliver(1, "install", FUEL).unwrap();
            let after = publish(&mut machine, 1);
            assert_eq!(effects(&after), [vec![1]]);
            report(&after, json!({"raw":receipt.raw, "whole":receipt.whole}));
        }
        "funded" | "exact-control" | "retry" => {
            assert_eq!(before.frontier, 1);
            assert_eq!(effects(&before), [vec![1]]);
            let a = machine.deliver(2, "point", FUEL).unwrap();
            let mut one_short = serde_json::Value::Null;
            let b = if stage == "retry" {
                let expected_raw: u64 =
                    env::var("IH_BOOLEAN_DURABLE_RAW").unwrap().parse().unwrap();
                let expected_whole: u64 = env::var("IH_BOOLEAN_DURABLE_WHOLE")
                    .unwrap()
                    .parse()
                    .unwrap();
                let prefix = machine.usage();
                let Err(Error::Fuel {
                    attempted_raw: Some(raw),
                    attempted_whole: Some(whole),
                    last_settled_raw: settled,
                    ..
                }) = machine.deliver(3, "point", expected_whole - 1)
                else {
                    panic!("expected one-short refusal");
                };
                assert_eq!(whole, expected_whole);
                assert!(0 < settled && settled < raw && raw <= expected_raw);
                let replay = machine.usage();
                assert_eq!(
                    (replay.inputs, replay.output_records, replay.output_bytes),
                    (prefix.inputs, prefix.output_records, prefix.output_bytes)
                );
                assert_eq!(
                    (
                        replay.recovery_attempts,
                        replay.replay_executions,
                        replay.replay_raw
                    ),
                    (1, 1, u128::from(a.raw))
                );
                assert_eq!(machine.committed().unwrap(), before);
                let exact = machine.deliver(3, "point", expected_whole).unwrap();
                assert_eq!(
                    (exact.raw, exact.whole, exact.remaining),
                    (expected_raw, expected_whole, 0)
                );
                one_short = json!({"raw":raw,"whole":whole,"settled":settled,"replay":a.raw,
                                  "recovery":replay.recovery_spent});
                exact
            } else if stage == "exact-control" {
                let whole = env::var("IH_BOOLEAN_DURABLE_WHOLE")
                    .unwrap()
                    .parse()
                    .unwrap();
                let exact = machine.deliver(3, "point", whole).unwrap();
                assert_eq!(exact.remaining, 0);
                exact
            } else {
                machine.deliver(3, "point", FUEL).unwrap()
            };
            assert_eq!(machine.committed().unwrap(), before);
            let after = publish(&mut machine, 3);
            assert_eq!(
                effects(&after),
                [vec![1], vec![41, 7], vec![2], vec![42, 7], vec![2]]
            );
            report(
                &after,
                json!({"a":[a.raw,a.whole],"b":[b.raw,b.whole],"oneShort":one_short}),
            );
        }
        "cold" => {
            assert_eq!(before.frontier, 3);
            assert_eq!(
                effects(&before),
                [vec![1], vec![41, 7], vec![2], vec![42, 7], vec![2]]
            );
            let receipt = machine.deliver(4, "point", FUEL).unwrap();
            let after = publish(&mut machine, 4);
            assert_eq!(
                effects(&after),
                [
                    vec![1],
                    vec![41, 7],
                    vec![2],
                    vec![42, 7],
                    vec![2],
                    vec![43, 7],
                    vec![2]
                ]
            );
            report(
                &after,
                json!({"before":head(before.head),"raw":receipt.raw,"whole":receipt.whole}),
            );
        }
        _ => panic!("unexpected stage {stage}"),
    }
    machine.into_store().close().unwrap();
}
