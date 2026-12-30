//! A strict assignment's reference is resolved before its right-hand side
//! runs (ECMA-262 13.15.2 step 1.a, ResolveBinding), so a name that is
//! unresolvable then stays an unresolvable reference, and `PutValue` throws
//! a `ReferenceError` (6.2.5.6 step 3.a) even when the right-hand side has
//! since created the global. XS completes these programs; Iron Horse follows
//! the specification (test262
//! `language/identifier-resolution/assign-to-global-undefined.js`).

fn ironhorse_result(source: &str) -> String {
    let run = ironhorse_262::dual_run(source).expect("XS oracle machine");
    run.ironhorse_result
}

const CATCH: &str = "var r='completed'; try{BODY}catch(e){r=e.constructor.name+':'+e.message} r";

fn strict(body: &str) -> String {
    format!("'use strict'; {}", CATCH.replace("BODY", body))
}

fn sloppy(body: &str) -> String {
    CATCH.replace("BODY", body)
}

#[test]
fn strict_assignment_to_a_name_created_by_its_right_hand_side_throws() {
    assert_eq!(
        ironhorse_result(&strict("undeclared = (this.undeclared = 5);")),
        "ReferenceError:set undeclared: undefined property"
    );
    assert_eq!(
        ironhorse_result(&strict(
            "late = (Object.defineProperty(globalThis, 'late', {value: 1, writable: true, configurable: true}), 2);"
        )),
        "ReferenceError:set late: undefined property"
    );
}

#[test]
fn resolvable_and_sloppy_assignments_are_unchanged() {
    // A name resolvable when the reference is taken is written.
    assert_eq!(
        ironhorse_result(&strict(
            "this.present = 0; present = 5; r = String(present);"
        )),
        "5"
    );
    // An inherited global binding resolves through the global's prototype.
    assert_eq!(
        ironhorse_result(&strict(
            "Object.prototype.inherited = 0; inherited = 7; r = String(inherited);"
        )),
        "7"
    );
    // Sloppy code creates the global either way.
    assert_eq!(
        ironhorse_result(&sloppy(
            "undeclared = (this.undeclared = 5); r = String(undeclared);"
        )),
        "5"
    );
    // A strict store to a name absent throughout still throws as before.
    assert_eq!(
        ironhorse_result(&strict("absent = 1;")),
        "ReferenceError:set absent: undefined property"
    );
    // A compound assignment reads first, so an absent name is the read's error.
    assert_eq!(
        ironhorse_result(&strict("missing += 1;")),
        "ReferenceError:get missing: undefined variable"
    );
}

#[test]
fn a_strict_function_resolves_its_reference_before_the_right_hand_side() {
    assert_eq!(
        ironhorse_result(&strict(
            "(function(){ fromFunction = (globalThis.fromFunction = 1); })();"
        )),
        "ReferenceError:set fromFunction: undefined property"
    );
    assert_eq!(
        ironhorse_result(&strict(
            "globalThis.declared = 0; (function(){ declared = 3; })(); r = String(declared);"
        )),
        "3"
    );
}
