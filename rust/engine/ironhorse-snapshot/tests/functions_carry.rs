//! Atomic retained guest-callability persistence (`FUNC`, schema v15).
//! Defining-crank bytecode, function metadata, bound-function slots,
//! constructor prototype links, and deleted metadata travel together.

#[path = "common/twin.rs"]
mod carry;
mod common;
use carry::{compile, crank, sig, twin};

use common::TempDir;

use ironhorse_snapshot::image::{read_machine, write_machine_unchecked};
use ironhorse_snapshot::machine::{
    begin_store_session, from_snapshot_bytes, resume_from_store, resume_from_store_lazy,
    MachineSnapshot,
};
use ironhorse_snapshot::store::MemoryStore;
use ironhorse_snapshot::store_file::FileStore;
use ironhorse_snapshot::SnapshotError;
use ironhorse_vm::Interp;

fn assert_memory_and_file(name: &str, first: &str, observations: &[&str], expected: &[&str]) {
    let mut memory = MemoryStore::new();
    let seen = twin(first, observations, &mut memory);
    assert_eq!(
        seen.iter()
            .map(|(_, _, value, _)| value.as_str())
            .collect::<Vec<_>>(),
        expected,
    );

    let dir = TempDir::new(name);
    let mut file = FileStore::open(dir.join("heap.ihstore")).expect("open");
    twin(first, observations, &mut file);
}

#[test]
fn closure_capture_survives_resume() {
    assert_memory_and_file(
        "ih-functions-closure",
        "var f = 0; var t = 0; \
         (function () { var x = 40; f = function (y) { return x + y; }; })(); t = 7; t",
        &["var f; var t; t = f(2); t"],
        &["42"],
    );
}

fn machine_with_shared_ranges() -> Interp {
    let (bytecode, names) = compile("var groups = []; 0");
    let mut machine = Interp::new();
    machine.link_intrinsics(&names);
    assert!(machine.run(&bytecode).completed);

    let seed = "var groups; \
                var make = function (x) { return function (y) { return x + y; }; }; \
                var base = groups.length; \
                groups.push(make, make(base + 10), make(base + 20)); 0";
    assert!(crank(&mut machine, seed).0);
    assert!(crank(&mut machine, seed).0);
    machine
}

#[test]
fn shared_ranges_keep_distinct_captures_and_segments_across_eager_restore() {
    let machine = machine_with_shared_ranges();
    let bytes = machine.write_snapshot(&sig()).expect("snapshot");
    let image = read_machine(&bytes, &sig()).expect("read function rows");
    let functions = &image.function_state.functions;
    assert_eq!(functions.len(), 6, "two retained makers and four closures");
    for rows in functions.chunks_exact(3) {
        let [maker, first, last] = rows else {
            unreachable!("three rows per defining crank")
        };
        assert_eq!(first.segment, last.segment);
        assert_eq!(first.body_start, last.body_start);
        assert_eq!(first.body_len, last.body_len);
        assert_ne!(first.closures, last.closures);
        assert_eq!(maker.segment, first.segment);
        let outer_start = maker.body_start.expect("maker start");
        let inner_start = first.body_start.expect("closure start");
        assert!(outer_start < inner_start);
        assert!(inner_start + first.body_len <= outer_start + maker.body_len);
    }
    assert_ne!(functions[1].segment, functions[4].segment);
    assert_eq!(functions[1].body_start, functions[4].body_start);
    assert_eq!(functions[1].body_len, functions[4].body_len);

    const PROBE: &str = "var groups; groups[1](1) + ':' + groups[2](2) + ':' + \
                         groups[4](3) + ':' + groups[5](4) + ':' + groups[0](30)(5)";
    let dir = TempDir::new("ih-functions-shared-ranges");
    let path = dir.join("heap.ihstore");
    let expected = {
        let mut store = FileStore::open(&path).expect("open");
        let mut live = begin_store_session(machine, &sig(), &mut store)
            .map_err(|(_, error)| error)
            .expect("begin");
        crank(live.machine_mut(), PROBE)
    };
    assert!(expected.0);
    assert_eq!(expected.2, "11:22:16:27:35");

    let mut blob = from_snapshot_bytes(&bytes, &sig()).expect("blob restore");
    assert_eq!(crank(&mut blob, PROBE), expected);
    let store = FileStore::open(path).expect("reopen");
    let mut resumed = resume_from_store(&store, &sig()).expect("eager restore");
    assert_eq!(crank(resumed.machine_mut(), PROBE), expected);
}

#[test]
fn shared_range_rows_still_validate_later_owners() {
    let machine = machine_with_shared_ranges();
    let bytes = machine.write_snapshot(&sig()).expect("snapshot");
    let mut image = read_machine(&bytes, &sig()).expect("read function rows");
    let rows = &image.function_state.functions;
    let [.., first, last] = rows.as_slice() else {
        panic!("fixture must retain two closures from its second defining crank")
    };
    assert_eq!(
        (last.segment, last.body_start, last.body_len),
        (first.segment, first.body_start, first.body_len)
    );
    image.function_state.functions.last_mut().unwrap().owner = u32::MAX;
    match from_snapshot_bytes(&write_machine_unchecked(&image), &sig()) {
        Err(SnapshotError::Corrupt("slot index out of arena bounds")) => {}
        Err(other) => panic!("wrong later-owner refusal: {other:?}"),
        Ok(_) => panic!("a shared body must still require a valid owner for every row"),
    }
}

#[test]
fn bound_function_state_survives_resume() {
    assert_memory_and_file(
        "ih-functions-bound",
        "var base = 0; var bound = 0; var t = 0; \
         base = function (a, b) { return a + b; }; \
         bound = base.bind(null, 20); t = 7; t",
        &["var bound; var t; t = bound(22); t"],
        &["42"],
    );
}

#[test]
fn constructor_links_survive_resume() {
    assert_memory_and_file(
        "ih-functions-constructor",
        "var F = 0; var held = 0; var t = 0; \
         F = function (x) { this.x = x; }; held = F.prototype; t = 7; t",
        &["var F; var held; var t; var o = 0; \
             o = new F(42); t = o.x + ':' + (o instanceof F) + ':' + (F.prototype === held); t"],
        &["42:true:true"],
    );
}

#[test]
fn deleted_function_metadata_stays_deleted() {
    assert_memory_and_file(
        "ih-functions-deleted-meta",
        "var f = 0; var t = 0; f = function named(a, b) { return a + b; }; \
         delete f.name; delete f.length; t = 7; t",
        &[
            "var f; var t; t = (Object.getOwnPropertyDescriptor(f, 'name') === undefined) + \
             ':' + (Object.getOwnPropertyDescriptor(f, 'length') === undefined); t",
        ],
        &["true:true"],
    );
}

#[test]
fn lazy_resume_keeps_cross_crank_callability() {
    use std::cell::RefCell;
    use std::rc::Rc;

    let (bytecode, names) =
        compile("var f = 0; var t = 0; f = function (x) { return x + 1; }; t = 7; t");
    let mut machine = Interp::new();
    machine.link_intrinsics(&names);
    assert!(machine.run(&bytecode).completed);
    let store = Rc::new(RefCell::new(MemoryStore::new()));
    drop(
        begin_store_session(machine, &sig(), &mut *store.borrow_mut())
            .map_err(|(_, error)| error)
            .expect("begin"),
    );
    let mut resumed = resume_from_store_lazy(store, &sig()).expect("lazy resume");
    assert_eq!(
        crank(resumed.machine_mut(), "var f; var t; t = f(41); t").2,
        "42"
    );
}

#[test]
fn blob_resume_keeps_cross_crank_callability() {
    let (bytecode, names) =
        compile("var f = 0; var t = 0; f = function (x) { return x * 2; }; t = 7; t");
    let mut machine = Interp::new();
    machine.link_intrinsics(&names);
    assert!(machine.run(&bytecode).completed);
    let bytes = machine.write_snapshot(&sig()).expect("snapshot");
    let mut resumed = from_snapshot_bytes(&bytes, &sig()).expect("restore");
    assert_eq!(crank(&mut resumed, "var f; var t; t = f(21); t").2, "42");
}

#[test]
fn malformed_function_rows_are_refused() {
    let (bytecode, names) =
        compile("var f = 0; var t = 0; f = function (x) { return x + 1; }; t = 7; t");
    let mut machine = Interp::new();
    machine.link_intrinsics(&names);
    assert!(machine.run(&bytecode).completed);
    let bytes = machine.write_snapshot(&sig()).expect("snapshot");
    let image = read_machine(&bytes, &sig()).expect("read FUNC");
    assert_eq!(image.function_state.functions.len(), 1);

    let mut duplicate = image.clone();
    duplicate
        .function_state
        .functions
        .push(duplicate.function_state.functions[0].clone());
    match from_snapshot_bytes(&write_machine_unchecked(&duplicate), &sig()) {
        Err(SnapshotError::Corrupt("function state: owners not strictly ascending")) => {}
        Err(other) => panic!("wrong duplicate-owner refusal: {other:?}"),
        Ok(_) => panic!("duplicate function owners must not restore"),
    }

    let mut out_of_range = image;
    out_of_range.function_state.functions[0].body_start = Some(u64::MAX);
    match from_snapshot_bytes(&write_machine_unchecked(&out_of_range), &sig()) {
        Err(SnapshotError::Corrupt("function state: body range overflow")) => {}
        Err(other) => panic!("wrong body-range refusal: {other:?}"),
        Ok(_) => panic!("an overflowing function body must not restore"),
    }
}

#[test]
fn collection_compacts_unreferenced_code_segments() {
    let (bytecode, names) = compile("var f = 0; var t = 0; t = 7; t");
    let mut machine = Interp::new();
    machine.link_intrinsics(&names);
    assert!(machine.run(&bytecode).completed);
    for increment in 0..12 {
        let source = format!(
            "var f; var t; f = function (x) {{ return x + {increment}; }}; t = {increment}; t"
        );
        assert!(crank(&mut machine, &source).0);
    }
    assert!(machine.retained_code_segment_count() >= 12);
    machine.collect_garbage().unwrap();
    assert_eq!(machine.retained_code_segment_count(), 1);
    assert_eq!(crank(&mut machine, "var f; var t; t = f(31); t").2, "42");
}
