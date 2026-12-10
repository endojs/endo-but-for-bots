//! Hardening large inbound byte frames, on XS and Ironhorse alike.
//!
//! `ironhorse-vm/tests/harden_large_bytes.rs` bounds what hardening a large
//! `Uint8Array` costs on Ironhorse under the SES boot. This is its
//! differential half. It cannot run that boot on the pinned XS oracle: XS
//! 8.3.1's compiler refuses the `'use strict'` that follows the boot's
//! prologue arrow with `invalid directive` (Ironhorse's compiler had the
//! same fault until `242b339b`; see `packages/ironhorse-prelude/prelude.js`).
//! It runs instead
//! the hardener the Ironhorse prelude installs before lockdown,
//! `packages/harden/make-hardener.js` (the same purely indexed fast path as
//! the SES copy), evaluated as a script, crank by crank on both engines. The
//! observable results must agree: the frame freezes, its view comes out
//! non-extensible with a frozen prototype and still-writable elements, an
//! expando is refused, an expando-bearing view still takes the full walk and
//! has its expando's value hardened, and each pure view takes the fast path
//! exactly once.
use ironhorse_262::dual_run_cranks;

fn hardener_script() -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../packages/harden/make-hardener.js");
    let source = std::fs::read_to_string(&path).expect("packages/harden/make-hardener.js");
    // A module's two exports, as script declarations.
    let script = source.replace("\nexport const ", "\nconst ");
    assert!(!script.contains("\nexport "), "a new export to strip");
    format!(
        "{script}\n\
         globalThis.__harden = makeHardener({{ traversePrototypes: true }}); \
         globalThis.__fast = getFreezeTypedArrayFastPathCount; 'ok'"
    )
}

/// Harden a frame around an `n`-byte view and report what a receiver can
/// observe of it, and how many views took the fast path.
fn frame(n: usize, expando: bool) -> String {
    let last = n - 1;
    let expando = if expando {
        "Object.defineProperty(f.value, 'e', { value: {}, writable: true, configurable: true });"
    } else {
        ""
    };
    format!(
        "{{ const f = {{ done: false, value: new Uint8Array({n}) }}; {expando} \
         f.value[{last}] = 7; const before = __fast(); \
         let r; try {{ __harden(f); \
           r = [Object.isFrozen(f), Object.isExtensible(f.value), \
             Object.isFrozen(Object.getPrototypeOf(f.value)), f.value.length, \
             f.value[{last}], (f.value[{last}] = 9, f.value[{last}]), \
             Reflect.defineProperty(f.value, 'x', {{ value: 1 }}), \
             f.value.e === undefined || Object.isFrozen(f.value.e), \
             __fast() - before].join(); \
         }} catch (e) {{ r = 'threw ' + e; }} r }}"
    )
}

#[test]
fn hardening_large_frames_agrees_with_xs() {
    let cases = [
        (64 * 1024, false, "true,false,true,65536,7,9,false,true,1"),
        (256 * 1024, false, "true,false,true,262144,7,9,false,true,1"),
        (64 * 1024, true, "true,false,true,65536,7,9,false,true,0"),
    ];
    let mut sources = vec![hardener_script()];
    sources.extend(cases.iter().map(|&(n, expando, _)| frame(n, expando)));
    let runs = std::thread::Builder::new()
        .stack_size(ironhorse_vm::NATIVE_STACK_BYTES)
        .spawn(move || {
            let sources: Vec<&str> = sources.iter().map(String::as_str).collect();
            dual_run_cranks(&sources).expect("the oracle machine starts")
        })
        .unwrap()
        .join()
        .unwrap();
    assert_eq!(
        runs.len(),
        cases.len() + 1,
        "a crank did not complete on both engines: {:?}",
        runs.last().map(|r| (
            &r.agreement,
            &r.oracle_result,
            &r.oracle_error,
            &r.ironhorse_result,
            &r.ironhorse_halt
        ))
    );
    assert_eq!(runs[0].oracle_result, "ok");
    assert_eq!(runs[0].ironhorse_result, "ok");
    for (run, (n, expando, expected)) in runs[1..].iter().zip(cases) {
        assert_eq!(
            run.oracle_result, expected,
            "XS, {n} bytes, expando {expando}"
        );
        assert_eq!(
            run.ironhorse_result, expected,
            "Ironhorse, {n} bytes, expando {expando}"
        );
    }
}
