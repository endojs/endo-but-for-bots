//! The generic Array builtins write, read, test and delete element indexes
//! without minting a property key per index.
//!
//! The property-key table is a monotone `u16` namespace for the life of a
//! machine, and a snapshot carries it whole. Guest code that exhausts it
//! leaves the machine unable to create any fresh property name again. The
//! interpreter's own `a[i] = v` path stores an index without a name; the
//! generic path of `fill`, `reverse`, `concat`, spread and `apply` used to
//! spell every index as a decimal string and intern it, so one
//! `new Array(70000).fill(1)` spent the whole guest budget in under a second
//! and every later crank that needed a new name failed with
//! `RangeError: property key space exhausted`.

use ironhorse_vm::{Interp, NATIVE_STACK_BYTES};

fn compile(source: &str) -> (Vec<u8>, Vec<ironhorse_vm::SymbolName>) {
    let (bytecode, names) = ironhorse_compile::compile_atoms(source).expect("fixture compiles");
    (bytecode, ironhorse_vm::parse_symbols(&names))
}

/// Run `source` as one crank on a fresh machine, on a thread of the
/// documented stack size, and answer the top-level binding `r` with the
/// key table's extent before and after the crank.
fn run(source: &'static str) -> (Option<String>, u16, u16) {
    std::thread::Builder::new()
        .stack_size(NATIVE_STACK_BYTES)
        .spawn(move || {
            let (bytecode, names) = compile(source);
            let mut machine = Interp::new();
            machine.link_intrinsics(&names);
            let before = machine.first_runtime_intern_id();
            let _ = machine.run(&bytecode);
            let after = machine.first_runtime_intern_id();
            (machine.global_string("r"), before, after)
        })
        .expect("spawn the contract-stack thread")
        .join()
        .expect("the engine must halt, never panic or abort")
}

/// Run an index-only script: it must complete with `expected` and leave the
/// key table exactly as long as it found it.
fn assert_mints_nothing(source: &'static str, expected: &str) {
    let (observed, before, after) = run(source);
    assert_eq!(observed.as_deref(), Some(expected), "{source}");
    assert_eq!(before, after, "the key table grew: {source}");
}

#[test]
fn fill_over_a_holey_array_leaves_fresh_names_available() {
    let (observed, _, _) = run(r#"
        var r = "";
        try { var a = new Array(70000).fill(1); r += a[69999] }
        catch (e) { r += e.name }
        var n = 0;
        try {
            for (var i = 0; i < 3000; i++) { var o = {}; o["fresh" + i] = 1; n++ }
            r += ":made" + n
        } catch (e) { r += ":poisoned-after" + n }
    "#);
    assert_eq!(observed.as_deref(), Some("1:made3000"));
}

#[test]
fn fill_mints_nothing() {
    assert_mints_nothing(
        "var a = new Array(70000).fill(1); var r = '' + a[69999] + a.length;",
        "170000",
    );
}

#[test]
fn reverse_mints_nothing() {
    assert_mints_nothing(
        "var a = []; a.length = 1e5; a[0] = 1; a.reverse(); var r = '' + a[99999] + (0 in a);",
        "1false",
    );
}

#[test]
fn spread_concat_apply_and_copy_within_mint_nothing() {
    assert_mints_nothing(
        "var a = []; a.length = 70000; a[3] = 5; a[69998] = 7;
         var s = [...a]; var c = a.concat(a);
         var m = Math.max.apply(null, a);
         a.copyWithin(0, 1);
         var r = [s.length, s[69998], c.length, c[69998 + 70000], m, a[2], a[69997], 69999 in a].join();",
        "70000,7,140000,7,NaN,5,7,false",
    );
}

#[test]
fn shift_unshift_splice_and_pop_over_holey_arrays_mint_nothing() {
    // `splice` reads `constructor` for its species, a fixed engine name the
    // program table already holds once the fixture names it.
    assert_mints_nothing(
        "var a = []; a.length = 70000; a[5] = 9; a.constructor;
         a.unshift(1); a.shift(); a.splice(1, 1); a.splice(0, 0, 2);
         a.length = 70000; a[69999] = 3; var p = a.pop();
         var r = [a.length, a[5], p].join();",
        "69999,9,3",
    );
}

#[test]
fn generic_paths_over_array_likes_mint_nothing() {
    assert_mints_nothing(
        "var o = { length: 70000 }; o[3] = 4;
         Array.prototype.fill.call(o, 1, 69990);
         Array.prototype.reverse.call(o);
         var r = [o[69996], o[0], o[9], 69990 in o].join();",
        "4,1,1,false",
    );
}

#[test]
fn filled_holey_array_enumerates_in_ascending_index_order() {
    assert_mints_nothing(
        "var a = new Array(5).fill(0); a.reverse(); a.x = 1;
         var r = Object.keys(a).join();",
        "0,1,2,3,4,x",
    );
}
