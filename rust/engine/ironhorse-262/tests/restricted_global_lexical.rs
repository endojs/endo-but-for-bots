//! A Script's top-level lexical declaration may not shadow a non-configurable
//! property of the global object: GlobalDeclarationInstantiation step 5.c-d
//! (ECMA-262 16.1.7, HasRestrictedGlobalProperty) throws a `SyntaxError`
//! before any declaration is instantiated, so `let undefined;` at global scope
//! never runs. XS compiles a script with its eval shape and completes these
//! programs; Iron Horse follows the specification (test262
//! `language/global-code/decl-lex-restricted-global.js`).

fn ironhorse_result(source: &str) -> String {
    let run = ironhorse_262::dual_run(source).expect("XS oracle machine");
    run.ironhorse_result
}

/// The uncaught error a program ends with, and that it never completed.
fn assert_restricted(source: &str, name: &str) {
    let run = ironhorse_262::dual_run(source).expect("XS oracle machine");
    let error = &run.ironhorse_error;
    assert!(
        error.contains("SyntaxError") && error.contains(&format!("{name}: restricted variable")),
        "{source:?} threw {error:?}, answered {:?}",
        run.ironhorse_result
    );
}

#[test]
fn a_top_level_lexical_naming_a_non_configurable_global_throws() {
    assert_restricted("let undefined;", "undefined");
    assert_restricted("'use strict'; let undefined;", "undefined");
    assert_restricted("const NaN = 1;", "NaN");
    assert_restricted("'use strict'; class Infinity {}", "Infinity");
    // A closure-captured lexical is declared with NEW_CLOSURE, not NEW_LOCAL.
    assert_restricted(
        "let undefined; (function () { return undefined; });",
        "undefined",
    );
}

#[test]
fn the_check_runs_before_any_var_is_hoisted() {
    // Nothing of the script runs: the `var` initializer never executes.
    assert_restricted(
        "var hoisted = globalThis.ran = 1; let undefined;",
        "undefined",
    );
    assert_restricted("'use strict'; var hoisted; function f() {} let NaN;", "NaN");
}

#[test]
fn a_restricted_lexical_beside_a_first_block_still_throws() {
    assert_restricted("{ let a; } let undefined;", "undefined");
    assert_restricted("let NaN; { let b; { let c; } }", "NaN");
    assert_restricted(
        "'use strict'; for (let i = 0; i < 1; i++) {} const Infinity = 1;",
        "Infinity",
    );
    assert_restricted(
        "{ let a = function () { let NaN; { let d; } return a; }; } let undefined;",
        "undefined",
    );
}

#[test]
fn other_lexical_declarations_are_unchanged() {
    // A configurable global may be shadowed by a global lexical.
    assert_eq!(ironhorse_result("let Array = 1; Array"), "1");
    assert_eq!(ironhorse_result("'use strict'; const Math = 2; Math"), "2");
    // A block, a function body and an eval each have their own scope.
    assert_eq!(
        ironhorse_result("0; { let undefined = 3; } typeof undefined"),
        "undefined"
    );
    // A first statement that opens a scope declares its slots right after
    // the Script's own, and those are still not the Script's.
    assert_eq!(
        ironhorse_result("{ let undefined = 3; } typeof undefined"),
        "undefined"
    );
    assert_eq!(
        ironhorse_result("{ { let NaN = 3; } let x; } let y = 1; y"),
        "1"
    );
    assert_eq!(
        ironhorse_result("l: { let undefined = 3; if (undefined) break l; } let z = 2; z"),
        "2"
    );
    assert_eq!(
        ironhorse_result("for (let NaN = 0; NaN < 2; NaN++) { if (NaN) break; } let w = 3; w"),
        "3"
    );
    assert_eq!(
        ironhorse_result("while (true) { let Infinity = 1; break; } 4"),
        "4"
    );
    assert_eq!(
        ironhorse_result("(function () { let undefined = 4; return undefined; })()"),
        "4"
    );
    assert_eq!(
        ironhorse_result("eval('let undefined = 5; undefined')"),
        "5"
    );
    assert_eq!(ironhorse_result("(0, eval)('let NaN = 6; NaN')"), "6");
    assert_eq!(
        ironhorse_result("'use strict'; eval('let NaN = 7; NaN')"),
        "7"
    );
    // A var naming a non-configurable global is allowed.
    assert_eq!(
        ironhorse_result("var undefined; typeof undefined"),
        "undefined"
    );
}
