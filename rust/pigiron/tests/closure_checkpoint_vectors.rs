#![forbid(unsafe_code)]
#![cfg(all(feature = "native-sqlite", not(target_arch = "wasm32")))]

use std::{env, process::Command};

use pigiron::{
    program_wire::{compile_artifact_for_profile, install_for_profile, ScriptProfile},
    sqlite::SqliteStore,
    store::{NextHead, PointKey, Publication, Space, StoreGroup, NATIVE_ERRORS_FORMAT},
    vm::{create_native_errors_compartment, run_delivery, DeliveryProgress, FuelAccounting},
};

#[allow(dead_code)]
#[path = "support/cold.rs"]
mod cold;

const PROFILE: ScriptProfile = ScriptProfile::NativeErrors;
const SETUP: &str = "let next; { let x = 0; next = function () { x = x + 1; return x; }; }";
const CALL: &str = "next();";
const SETUP_ADDRESS: &str = "09845d334691961dd6eeacc1bdfd8729d0a9ea6a17ffcd409c37760b08633eba";

// 6 Script instructions, 8 function instructions, 4 entry debits and 2 scope
// visits at each of the three references to x, plus terminal return dispatch and
// the discarded function-body scope slot. See closure-checkpoint-vectors.md.
const CALL_CREDITS: u64 = 6 + 8 + 4 + 3 * 2 + 2;

fn hex(text: &str) -> Vec<u8> {
    text.split_ascii_whitespace()
        .flat_map(|field| {
            assert_eq!(field.len() % 2, 0);
            (0..field.len())
                .step_by(2)
                .map(|start| u8::from_str_radix(&field[start..start + 2], 16).unwrap())
        })
        .collect()
}

fn artifact(source_digest: &str, constants: &str, functions: &str, code: &str) -> Vec<u8> {
    let mut body = Vec::new();
    for frame in [constants, functions, "00000000", code] {
        let bytes = hex(frame);
        body.extend(u32::try_from(bytes.len()).unwrap().to_le_bytes());
        body.extend(bytes);
    }
    let mut bytes = hex("50494749524f4e00 0100 1a00 0100 0000 ffffff03");
    bytes.extend(u32::try_from(body.len()).unwrap().to_le_bytes());
    bytes.extend(hex(source_digest));
    bytes.extend(body);
    bytes
}

fn seed(store: &SqliteStore) {
    let mut group = store.begin(None).unwrap();
    create_native_errors_compartment(&mut group, 1, &[]).unwrap();
    let empty = artifact(
        "53be62540369538b92198650fc4b34d2bd01766dcddb8bd68a12eff61f52c615",
        "00000000",
        "01000000 00000000 0e000000 0000 00000000 0000 0000 0000 00000000 00000000",
        "3e 00000000 00000000 00000000 2f",
    );
    let setup = artifact(
        "e3e7ee31d7a37462d0a175cc70fdab9e60fa851ca6965f7d39cb63db2b0dd8b6",
        "04000000 01 0000000000000000 01 000000000000f03f
         02 01000000 7800 02 04000000 6e00650078007400",
        "02000000
         00000000 3d000000 0000 00000000 0100 0000 0000 00000000 00000000
         3d000000 27000000 0000 04000000 0200 0000 0000 00000000 00000000",
        "3e 01000000 03000000 01 00000000 00000000
         10 19 03000000 23 2b
         16 01000000 02000000 01
         01 00000000 19 02000000 23
         30 01000000 1a 03000000 2e 15 2c 2f
         3e 00000000 00000000 00000000
         17 02000000 01 01000000 25 00 1a 02000000 2e
         17 02000000 31 10 31",
    );
    let call = artifact(
        "8709b58dc0dbfef95587b141197732ce6e30b40e52a9119f79455fd36fa4d58a",
        "01000000 02 04000000 6e00650078007400",
        "01000000 00000000 1a000000 0000 00000000 0200 0000 0000 00000000 00000000",
        "3e 00000000 00000000 00000000 10 17 00000000 29 00000000 2e 2f",
    );
    let artifacts = [
        (
            "",
            empty,
            "235bd3d0792f017de690646b61fdb0dcc2f897b2acccdccb9affa542206dc1ad",
        ),
        (SETUP, setup, SETUP_ADDRESS),
        (
            CALL,
            call,
            "1539c5d35b26ba3d3c81a314474258a99d3c6c5b905ba2a1aceb9b082be2b9d7",
        ),
    ];
    for (source, expected, digest) in &artifacts {
        let compiled = compile_artifact_for_profile(source, PROFILE).unwrap();
        assert_eq!(compiled.bytes(), expected, "{source:?}");
        assert_eq!(compiled.identity().as_slice(), hex(digest));
        install_for_profile(&mut group, 1, &compiled, PROFILE).unwrap();
    }

    let progress = run_delivery(&mut group, 1, SETUP, 1_000).unwrap();
    assert!(matches!(progress, DeliveryProgress::Quiescent { .. }));
    commit(group, "setup");

    let head = store.snapshot().unwrap().unwrap();
    for (_, artifact, digest) in artifacts {
        let address = hex(digest);
        let grant = point(
            Space::Execution,
            b"admit:",
            &1u64.to_be_bytes(),
            &artifact[24..56],
        );
        let code = PointKey {
            space: Space::Code,
            key: address.clone(),
        };
        assert_eq!(
            store.read(&head, &[grant, code]).unwrap(),
            [Some(address), Some(artifact)]
        );
    }
}

fn commit(group: impl StoreGroup, revision: &str) {
    assert!(matches!(
        group.commit(
            NextHead {
                revision: revision.into(),
                format_version: NATIVE_ERRORS_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[],
        ),
        Publication::Committed(_)
    ));
}

fn point(space: Space, prefix: &[u8], id: &[u8; 8], suffix: &[u8]) -> PointKey {
    PointKey {
        space,
        key: [prefix, id, suffix].concat(),
    }
}

#[derive(Debug, Eq, PartialEq)]
struct CapturedCell {
    key: PointKey,
    closure: Vec<u8>,
}

fn inspect(store: &SqliteStore, frontier: &str, bits: &str) -> CapturedCell {
    let head = store.snapshot().unwrap().unwrap();
    assert_eq!(head.frontier, frontier);
    assert_eq!(head.format_version, NATIVE_ERRORS_FORMAT);
    let read = |key| store.read(&head, &[key]).unwrap().pop().unwrap().unwrap();
    let home = read(point(
        Space::Root,
        b"script-global/",
        &1u64.to_be_bytes(),
        b"",
    ));
    let next = read(point(
        Space::Execution,
        b"script-lexical/",
        &1u64.to_be_bytes(),
        b"next",
    ));
    let [3, 6, closure_id @ ..] = next.as_slice() else {
        panic!("unexpected next cell {next:?}");
    };
    let closure = read(point(
        Space::Execution,
        b"script-closure/",
        closure_id.try_into().unwrap(),
        b"",
    ));
    assert_eq!(closure.len(), 60);
    let mut prefix = hex(SETUP_ADDRESS);
    prefix.extend(1u32.to_be_bytes());
    prefix.extend(1u64.to_be_bytes());
    prefix.extend(&home);
    assert_eq!(&closure[..52], prefix);
    let scope: [u8; 8] = closure[52..].try_into().unwrap();
    assert_ne!(scope.as_slice(), home);
    assert_ne!(scope.as_slice(), closure_id);
    assert_ne!(home, closure_id);

    assert_eq!(
        read(point(
            Space::Heap,
            &[1],
            home.as_slice().try_into().unwrap(),
            b""
        )),
        [1]
    );
    assert_eq!(read(point(Space::Heap, &[1], &scope, b"")), [1]);
    assert_eq!(
        read(point(
            Space::Heap,
            &[1],
            closure_id.try_into().unwrap(),
            b""
        )),
        [0x0e]
    );
    let key = point(Space::Execution, b"script-scope/", &scope, b"x");
    assert_eq!(read(key.clone()), cell(bits));
    CapturedCell { key, closure }
}

fn cell(bits: &str) -> Vec<u8> {
    [vec![3, 4], hex(bits)].concat()
}

fn call(group: &mut impl StoreGroup) {
    let progress = run_delivery(group, 1, CALL, CALL_CREDITS).unwrap();
    assert_eq!(
        progress,
        DeliveryProgress::Quiescent {
            fuel: FuelAccounting {
                schedule: "pigiron-script-work-26",
                initial: CALL_CREDITS,
                consumed: CALL_CREDITS,
                remaining: 0,
            }
        }
    );
}

// AOT-FORMAT-1, AOT-RESTART-1, HEAP-EXECUTION-1, TURN-DELIVERY-1, METER-BOUNDARY-1
#[test]
fn captured_cell_bytes_and_exact_fuel_survive_native_sqlite_reopen() {
    let warm_path = cold::Fixture::new();
    let warm = SqliteStore::open(warm_path.path()).unwrap();
    seed(&warm);
    let expected = inspect(&warm, "1", "0000000000000000");
    let mut warm_group = warm.begin(Some("setup")).unwrap();
    call(&mut warm_group);
    commit(warm_group, "one");
    assert_eq!(inspect(&warm, "2", "3ff0000000000000"), expected);
    let mut warm_group = warm.begin(Some("one")).unwrap();
    call(&mut warm_group);
    commit(warm_group, "two");
    assert_eq!(inspect(&warm, "3", "4000000000000000"), expected);

    let cold_path = cold::Fixture::new();
    let path = cold_path.path();
    seed(&SqliteStore::open(&path).unwrap());
    for (phase, frontier, bits) in [
        ("first", "2", "3ff0000000000000"),
        ("second", "3", "4000000000000000"),
    ] {
        let child = Command::new(env::current_exe().unwrap())
            .args(["--ignored", "--exact", "reopen_closure_checkpoint"])
            .env("PIGIRON_CLOSURE_CHECKPOINT_DB", &path)
            .env("PIGIRON_CLOSURE_CHECKPOINT_PHASE", phase)
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&child.stdout);
        let stderr = String::from_utf8_lossy(&child.stderr);
        assert!(child.status.success(), "{phase}: {stdout}\n{stderr}");
        let cold = SqliteStore::open(&path).unwrap();
        assert_eq!(inspect(&cold, frontier, bits), expected);
    }
}

#[test]
#[ignore = "spawned by captured_cell_bytes_and_exact_fuel_survive_native_sqlite_reopen"]
fn reopen_closure_checkpoint() {
    let phase = env::var("PIGIRON_CLOSURE_CHECKPOINT_PHASE").unwrap();
    let path = env::var_os("PIGIRON_CLOSURE_CHECKPOINT_DB").unwrap();
    let store = SqliteStore::open(path).unwrap();
    match phase.as_str() {
        "first" => {
            let expected = inspect(&store, "1", "0000000000000000");
            let setup_head = store.snapshot().unwrap().unwrap();
            let mut group = store.begin(Some("setup")).unwrap();
            let short = CALL_CREDITS - 1;
            let progress = run_delivery(&mut group, 1, CALL, short).unwrap();
            assert_eq!(
                progress,
                DeliveryProgress::FuelExhausted {
                    fuel: FuelAccounting {
                        schedule: "pigiron-script-work-26",
                        initial: short,
                        consumed: short,
                        remaining: 0,
                    }
                }
            );
            assert_eq!(store.snapshot().unwrap(), Some(setup_head.clone()));
            let key = [expected.key];
            let initial = vec![Some(cell("0000000000000000"))];
            assert_eq!(group.read(&key).unwrap(), initial);
            assert_eq!(store.read(&setup_head, &key).unwrap(), initial);
            call(&mut group);
            commit(group, "one");
        }
        "second" => {
            let mut group = store.begin(Some("one")).unwrap();
            call(&mut group);
            commit(group, "two");
        }
        _ => panic!("unexpected closure checkpoint phase {phase}"),
    }
}
