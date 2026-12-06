use ironhorse_compile::{compile_atoms_goal, Goal};
use ironhorse_snapshot::machine::{begin_publication_store_session, resume_indexed_publication_at};
use ironhorse_snapshot::store::HeapStore;
use ironhorse_store_sqlite::{indexed_publication_signature, SqliteHeapStore};
use ironhorse_vm::{parse_symbols, DeliveryCompletion, DeliveryControl, DeliveryLimits, Interp};
use std::{
    cell::RefCell,
    io::{self, Read, Write},
    path::Path,
    rc::Rc,
};

const PROFILE: [u8; 32] = [11; 32];
const WIDTH: usize = 1 << 16;
const ENTRY: &str = r#"
const out = new Uint8Array(8);
out[0] = m.get(1);
out[1] = history[0].charCodeAt(0);
emit(out);
"#;

fn seed(path: &Path, mib: usize) {
    let blocks = mib * 1024 * 1024 / WIDTH;
    let startup = format!(
        r#"lockdown();
globalThis.m = new Map([[1, 7]]);
globalThis.history = [];
for (let i = 0; i < {blocks}; i++) history.push("\v".repeat(32766));
void 0;"#
    );
    let (code, names) = compile_atoms_goal(&startup, Goal::Script, true).unwrap();
    let mut vm = Interp::new();
    vm.link_intrinsics(&parse_symbols(&names));
    vm.install_native_delivery_emit(7).unwrap();
    assert!(vm.run(&code).completed);
    assert!(vm.chunks().known_no_reusable_chunks());
    let mut store = SqliteHeapStore::create_indexed_publication(path, PROFILE).unwrap();
    let signature = indexed_publication_signature(PROFILE);
    let session = begin_publication_store_session(vm, &signature, &mut store, PROFILE, b"")
        .map_err(|(_, error)| error)
        .unwrap();
    drop(session);
    let manifest = store.manifest().unwrap();
    assert!(manifest.chunk_len >= (blocks * WIDTH) as u64);
    assert!(store.has_no_reusable_chunks(&manifest).unwrap());
}

fn phase(name: &str, vm: Option<&Interp>, rows: u64, raw: u64) {
    let (len, cap, ptr, resident) = vm.map_or((0, 0, 0, 0), |vm| {
        let arena = vm.chunks();
        let (cap, ptr) = arena.observe_chunk_storage();
        (arena.byte_size(), cap, ptr, arena.resident_extent_count())
    });
    println!(
        "phase {name} len={len} cap={cap} ptr={ptr} resident={resident} rows={rows} raw={raw}"
    );
    io::stdout().flush().unwrap();
    let mut next = [0; 1];
    io::stdin().lock().read_exact(&mut next).unwrap();
}

fn measure(path: &Path, mode: &str) {
    let (code, names) = compile_atoms_goal(ENTRY, Goal::Script, true).unwrap();
    let names = parse_symbols(&names);
    phase("baseline", None, 0, 0);
    let store = Rc::new(RefCell::new(
        SqliteHeapStore::open_indexed_publication(path, PROFILE).unwrap(),
    ));
    let metadata = store.borrow().read_publication_metadata(PROFILE).unwrap();
    let rows = || store.borrow().trial_read_counts().chunk_extents as u64;
    phase("open", None, rows(), 0);
    if mode == "none" {
        return;
    }

    let signature = indexed_publication_signature(PROFILE);
    let mut session = resume_indexed_publication_at(store.clone(), &signature, &metadata).unwrap();
    let arena = session.machine().chunks();
    assert!(arena.known_no_reusable_chunks());
    phase("attach", Some(session.machine()), rows(), 0);

    let extents = arena.byte_size().div_ceil(WIDTH) as u32;
    if mode != "cold" {
        for ext in 0..extents {
            arena.touch_extent(ext);
        }
        assert!(arena.is_fully_resident());
        phase("prefetch", Some(session.machine()), rows(), 0);
    }
    if mode == "evicted" {
        for ext in 0..extents {
            assert!(arena.evict_extent(ext));
        }
        assert_eq!(arena.resident_extent_count(), 0);
        phase("evict", Some(session.machine()), rows(), 0);
    }

    let byte_len = arena.byte_size();
    let outcome = session
        .run_indexed_delivery(
            &code,
            &names,
            DeliveryLimits {
                fuel: 100_000,
                max_output_records: 1,
                max_output_bytes: 8,
            },
            DeliveryControl::default(),
        )
        .unwrap()
        .unwrap();
    assert_eq!(outcome.completion, DeliveryCompletion::Return);
    assert_eq!(outcome.outputs.len(), 1);
    assert_eq!(outcome.outputs[0].tag, 7);
    assert_eq!(outcome.outputs[0].bytes, [7, 11, 0, 0, 0, 0, 0, 0]);
    assert_eq!(session.machine().chunks().byte_size() - byte_len, 12);
    phase(
        "append",
        Some(session.machine()),
        rows(),
        outcome.receipt.raw,
    );
    drop(session);
    phase("drop", None, rows(), 0);
}

fn main() {
    let args: Vec<_> = std::env::args_os().collect();
    let mode = args[1].to_str().unwrap();
    let path = Path::new(&args[2]);
    if mode == "seed" {
        seed(path, args[3].to_str().unwrap().parse().unwrap());
    } else {
        measure(path, mode);
    }
}
