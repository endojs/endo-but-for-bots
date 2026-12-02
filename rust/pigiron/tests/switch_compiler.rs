use pigiron::{
    compiler::{compile_script, compile_script_for_profile, CompileError, ScriptProfile},
    program_wire::{compile_artifact, load_artifact},
};

#[test]
fn switch_case_block_errors_are_proved_by_the_compiler() {
    for source in [
        "switch (0) { default: break; default: }",
        "switch (0) { case 0: let x; break; case 1: const x = 1; }",
        "switch (0) { case 0: function f() {} case 1: let f; }",
        "switch (0) { case 0: let f; case 1: function f() {} }",
        "switch (0) { case 0: function f() {} case 1: function f() {} }",
    ] {
        for profile in [ScriptProfile::Core, ScriptProfile::Bitwise] {
            assert_eq!(
                compile_script_for_profile(source, profile),
                Err(CompileError::SwitchSyntax),
                "{profile:?}: {source}"
            );
        }
    }

    for source in [
        "switch (0) { case 0: let x; break; default: { var x; } }",
        "switch (0) { case 0: var f; default: function f() {} }",
        "switch (0) { case 0: let [x] = []; default: const {x} = {}; }",
    ] {
        assert_eq!(
            compile_script_for_profile(source, ScriptProfile::Bitwise),
            Err(CompileError::SwitchSyntax),
            "{source}"
        );
    }
}

#[test]
fn other_errors_keep_their_classification_inside_switch() {
    for source in [
        "switch (0) { case 0: break; function f() { break; } }",
        "switch (0) { default: continue; }",
        "switch (0) { default: break missing; }",
        "switch (0) { case : }",
        "switch (0) { 1; }",
        "switch (0) { default: { let x; let x; } }",
        "break;",
    ] {
        assert_eq!(
            compile_script(source),
            Err(CompileError::Syntax),
            "{source}"
        );
    }
    let source = "switch (0) { case 0: class C {} default: let C; }";
    assert_eq!(
        compile_script_for_profile(source, ScriptProfile::Bitwise),
        Err(CompileError::Unsupported),
        "{source}"
    );
}

#[test]
fn switch_artifacts_verify_even_with_empty_or_abrupt_only_bodies() {
    for source in [
        "switch (0) {}",
        "switch (0) { case 0: default: case 1: }",
        "switch (0) { case 0: { if (true) break; function f() {} } default: }",
        "function f() { switch (0) { case 0: return 1; default: return 2; } } f();",
        "function f() { switch (0) { default: return 2; case 0: return 1; } } f();",
        "do { switch (0) { default: break; } break; } while (true);",
        "for (let i = 0; true; i += 1) { switch (i) { default: break; } break; }",
    ] {
        let artifact = compile_artifact(source).unwrap_or_else(|err| panic!("{source}: {err:?}"));
        load_artifact(artifact.bytes()).unwrap_or_else(|err| panic!("{source}: {err:?}"));
    }
}

#[cfg(feature = "conformance-cli")]
mod execution {
    use pigiron::{
        heap::Value,
        program_wire::{compile_artifact, install},
        store::{MemoryStore, Store},
        vm::{create_compartment, evaluate, Evaluation, GuestError},
    };

    fn run(source: &str) -> Evaluation {
        let store = MemoryStore::new();
        let mut group = store.begin(None).unwrap();
        create_compartment(&mut group, 1, &[]).unwrap();
        let artifact = compile_artifact(source).unwrap_or_else(|err| panic!("{source}: {err:?}"));
        install(&mut group, 1, &artifact).unwrap();
        evaluate(&mut group, 1, source, 5_000).unwrap().1.unwrap()
    }

    fn completes(source: &str, expected: Value) {
        let Evaluation::Completed(value) = run(source) else {
            panic!("abrupt completion: {source}");
        };
        assert_eq!(value, expected, "{source}");
    }

    #[test]
    fn dispatch_stops_testing_at_first_match_and_falls_through_in_source_order() {
        for (discriminant, expected) in [(1, "daAB"), (2, "dabB"), (3, "dabcDB")] {
            let source = format!(
                "let s = '';
                 function log(marker, value) {{ s += marker; return value; }}
                 switch (log('d', {discriminant})) {{
                     case log('a', 1): s += 'A';
                     default: if ({discriminant} !== 1) s += 'D';
                     case log('b', 2): s += 'B'; break;
                     case log('c', '3'): s += 'C';
                 }}
                 s;"
            );
            completes(&source, Value::from(expected));
        }
    }

    #[test]
    fn switch_lexical_scope_surrounds_tests_and_all_bodies() {
        completes(
            "let x = 1; let save;
             switch (x) {
                 case later(): let x = 7; save = function () { return x; };
                 default: function later() { return 1; } break;
             }
             x * 10 + save();",
            Value::Number(17.0),
        );
        assert!(matches!(
            run("let x = 1; switch (x) { case x: break; default: let x = 2; }"),
            Evaluation::Abrupt(GuestError::ReferenceError)
        ));
        assert!(matches!(
            run("switch (x) { default: function x() {} }"),
            Evaluation::Abrupt(GuestError::ReferenceError)
        ));
    }

    #[test]
    fn switch_break_preserves_completion_and_targets_the_nearest_statement() {
        for (source, expected) in [
            ("1; switch (0) {}", Value::Undefined),
            ("1; switch (0) { case 1: 2; }", Value::Undefined),
            ("1; switch (0) { default: break; }", Value::Undefined),
            (
                "switch (0) { case 0: 2; default: { let x = 3; { break; } } }",
                Value::Number(2.0),
            ),
            (
                "switch (0) { default: { 5; { break; } } }",
                Value::Number(5.0),
            ),
            (
                "switch (0) { default: for (let i = 0; true; i += 1) { break; } 6; }",
                Value::Number(6.0),
            ),
            (
                "let s = 0; while (true) {
                     switch (0) { default: switch (1) { default: break; } s = 7; break; }
                     s += 1; break;
                 } s;",
                Value::Number(8.0),
            ),
            (
                "function f() {
                     switch (0) { default: { return 9; } case 1: return 2; }
                 } f();",
                Value::Number(9.0),
            ),
        ] {
            completes(source, expected);
        }
    }
}
