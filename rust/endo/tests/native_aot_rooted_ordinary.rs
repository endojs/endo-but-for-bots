#![cfg(feature = "native-delivery")]

use endo::ironhorse_delivery::{DeliveryMachine, Error, Limits, Program};
use ironhorse_compile::{compile_atoms_goal, Goal};
use ironhorse_store_sqlite::SqliteHeapStore;
use ironhorse_vm::{disassemble, parse_symbols_checked, DeliveryReceipt};
use std::{env, fs, path::Path, process::Command};

const SEED: &str = include_str!(
    "../../engine/targets/native/fixtures/native-aot-closure-restart/ordinary-seed.js"
);
const INVOKE: &str = include_str!(
    "../../engine/targets/native/fixtures/native-aot-closure-restart/ordinary-invoke.js"
);
const SCRIPTS: &[(&str, &str)] = &[("seed", SEED), ("invoke", INVOKE)];
const FUNDED: u64 = 1_000_000;
const TAG: u32 = 7;
const RAW: u64 = 18_994_072;
const WHOLE: u64 = 289;

type Machine = DeliveryMachine<SqliteHeapStore>;

fn open(path: &Path, resume: bool) -> Machine {
    let program = Program::compile(SCRIPTS, TAG).unwrap();
    let store = SqliteHeapStore::open_publication(path, program.profile()).unwrap();
    if resume {
        DeliveryMachine::resume(store, program, Limits::default()).unwrap()
    } else {
        DeliveryMachine::create(store, program, Limits::default(), b"").unwrap()
    }
}

fn seed(machine: &mut Machine) {
    machine.deliver(1, "seed", FUNDED).unwrap();
    machine.publish([1; 16], b"seed").unwrap();
    let snapshot = machine.committed().unwrap();
    assert_eq!(snapshot.frontier, 1);
}

fn check_delivery(machine: &mut Machine, exact_fuel: Option<u64>) -> DeliveryReceipt {
    assert_eq!(machine.committed().unwrap().frontier, 1);
    let predecessor = machine.committed().unwrap();
    if let Some(fuel) = exact_fuel {
        let failure = machine.deliver(2, "invoke", fuel - 1).unwrap_err();
        println!("under-budget failure={failure:?}");
        assert!(matches!(
            failure,
            Error::Fuel {
                attempted_raw: Some(RAW),
                attempted_whole: Some(WHOLE),
                last_settled_raw: 18_863_000,
                remaining: 0,
            }
        ));
        assert_eq!(machine.committed().unwrap(), predecessor);
        assert_eq!(machine.usage().inputs, 0);
        assert_eq!(machine.usage().output_records, 0);
    }
    let receipt = machine
        .deliver(2, "invoke", exact_fuel.unwrap_or(FUNDED))
        .unwrap();
    assert_eq!((receipt.raw, receipt.whole), (RAW, WHOLE));
    assert_eq!(machine.committed().unwrap(), predecessor);
    if exact_fuel.is_some() {
        assert_eq!(receipt.remaining, 0);
    }
    machine.publish([2; 16], b"invoke").unwrap();
    let snapshot = machine.committed().unwrap();
    assert_eq!(snapshot.frontier, 2);
    let effects: Vec<_> = snapshot
        .pending
        .last()
        .unwrap()
        .effects
        .iter()
        .map(|effect| (effect.tag, effect.bytes.as_slice()))
        .collect();
    assert_eq!(
        effects,
        [
            (TAG, &[1, 1, 1, 1][..]),
            (TAG, &[47, 47, 8, 48, 47, 8, 51, 51][..]),
        ]
    );
    println!(
        "receipt raw={} whole={} remaining={} effects={effects:?}",
        receipt.raw, receipt.whole, receipt.remaining
    );
    receipt
}

fn child(mode: &str, path: &Path, receipt: DeliveryReceipt) {
    let output = Command::new(env::current_exe().unwrap())
        .args(["--exact", "ordinary_restart_worker", "--nocapture"])
        .env("IH_RESTART_MODE", mode)
        .env("IH_RESTART_DB", path)
        .env("IH_RESTART_RAW", receipt.raw.to_string())
        .env("IH_RESTART_WHOLE", receipt.whole.to_string())
        .output()
        .unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    let stderr = String::from_utf8(output.stderr).unwrap();
    println!("{stdout}{stderr}");
    assert!(output.status.success());
    assert!(stdout.contains("ordinary_restart_worker ... ok"));
}

#[test]
fn ordinary_restart_worker() {
    let Ok(mode) = env::var("IH_RESTART_MODE") else {
        return;
    };
    let path = env::var_os("IH_RESTART_DB").unwrap();
    let path = Path::new(&path);
    println!("phase={mode}, pid={}", std::process::id());
    match mode.as_str() {
        "seed" => seed(&mut open(path, false)),
        "reopen" => {
            let number = |key| env::var(key).unwrap().parse::<u64>().unwrap();
            let whole = number("IH_RESTART_WHOLE");
            let receipt = check_delivery(&mut open(path, true), Some(whole));
            assert_eq!(receipt.raw, number("IH_RESTART_RAW"));
            assert_eq!(receipt.whole, whole);
        }
        _ => panic!("unknown worker phase"),
    }
}

#[test]
fn ordinary_restart_and_exact_fuel() {
    let dir = tempfile::tempdir().unwrap();
    println!("phase=uninterrupted pid={}", std::process::id());
    let mut machine = open(&dir.path().join("uninterrupted.sqlite"), false);
    seed(&mut machine);
    let reference = check_delivery(&mut machine, None);
    let disk = dir.path().join("reopen.sqlite");
    child("seed", &disk, reference);
    child("reopen", &disk, reference);
}

#[test]
fn ordinary_restart_dispatch_count() {
    let dir = tempfile::tempdir().unwrap();
    let mut machine = open(&dir.path().join("dispatch.sqlite"), false);
    seed(&mut machine);
    let receipt = machine.deliver(2, "invoke", WHOLE).unwrap();
    assert_eq!(
        (receipt.raw, receipt.whole, receipt.remaining),
        (RAW, WHOLE, 0)
    );
    // The host checks full outcome equality against the accepted delivery
    // when replaying this journal entry after the following fuel failure.
    assert!(matches!(
        machine.deliver(3, "invoke", 0),
        Err(Error::Fuel { .. })
    ));
    let usage = machine.usage();
    assert_eq!(usage.replay_executions, 1);
    assert_eq!(usage.replay_raw, u128::from(RAW));
    assert_eq!(usage.replay_dispatches, 272);
    println!("dispatches={}", usage.replay_dispatches);
}

#[test]
fn ordinary_restart_disassembly() {
    for (name, source) in SCRIPTS {
        let (code, symbols) = compile_atoms_goal(source, Goal::Script, true).unwrap();
        let names = parse_symbols_checked(&symbols).unwrap();
        let names: Vec<_> = names.iter().map(|name| name.as_str()).collect();
        println!("{name} bytes={} symbols={names:?}", code.len());
        for (offset, opcode) in disassemble(&code) {
            println!("{offset} {opcode}");
        }
        if let Some(directory) = env::var_os("IH_RESTART_DUMP") {
            let directory = Path::new(&directory);
            fs::write(directory.join(format!("{name}.code")), &code).unwrap();
            fs::write(directory.join(format!("{name}.symbols")), &symbols).unwrap();
        }
    }
}
