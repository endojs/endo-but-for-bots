use pigiron::{
    compiler::{compile_script_for_profile, Binary, CompileError, Op},
    program_wire::{compile_artifact_for_profile, load_artifact, ScriptProfile, WireError},
};

const PROFILE: ScriptProfile = ScriptProfile::RegExp43;

fn literal_spellings(source: &str) -> Vec<(String, String)> {
    let program = compile_script_for_profile(source, PROFILE)
        .unwrap_or_else(|error| panic!("{source:?}: {error:?}"));
    program
        .ops()
        .iter()
        .chain(
            program
                .functions()
                .iter()
                .flat_map(|function| &function.ops),
        )
        .filter_map(|op| match op {
            Op::RegExpLiteral(literal) => Some((
                String::from_utf16(literal.body()).unwrap(),
                String::from_utf16(literal.flags()).unwrap(),
            )),
            _ => None,
        })
        .collect()
}

#[test]
fn parser_selects_lexical_goals_and_keeps_exact_units() {
    for (source, expected) in [
        (
            r#"let n = 24 / 3; n /= 2; if (n) /=x/g;"#,
            vec![("=x", "g")],
        ),
        (
            r#"{} /[/"'\x60{}()[]/ig;"#,
            vec![(r#"[/"'\x60{}()[]"#, "ig")],
        ),
        (
            "if (false) /x/; else /y/; while (false) /z/;",
            vec![("x", ""), ("y", ""), ("z", "")],
        ),
        ("let n = ({ a: 12 }).a\n/ 2;", vec![]),
        ("let n = (12 / 3) / 2;", vec![]),
        ("let n = 3; n /= /x/.lastIndex;", vec![("x", "")]),
        (
            r#""use strict"; `a${/[`{}]/.source}b${`${/\//}`}`;"#,
            vec![("[`{}]", ""), (r"\/", "")],
        ),
        (r#"function f() { return /𐐀/u; } f();"#, vec![("𐐀", "u")]),
        ("function f() { return\n/x/; } f();", vec![("x", "")]),
        ("function* f() { yield\n/=x/; }", vec![("=x", "")]),
        (
            r#"let a = (x = /[)]/) => /[}]/;"#,
            vec![("[)]", ""), ("[}]", "")],
        ),
        (
            r#"let a = async (x = /[)]/) => /[}]/;"#,
            vec![("[)]", ""), ("[}]", "")],
        ),
        (r#"let a = async(/[)]/.source);"#, vec![("[)]", "")]),
        (
            r#"class C { field = /[}]/; method(x = /x/) { return /y/; } }"#,
            vec![("[}]", ""), ("x", ""), ("y", "")],
        ),
        (
            "class C { get\n[/[\\]]/.source]() { return /x/; } }",
            vec![(r"[\]]", ""), ("x", "")],
        ),
        (r#"let a; [a = /[)]/] = [];"#, vec![("[)]", "")]),
        (r#"let a; for ([a = /[)]/] of [[]]) {}"#, vec![("[)]", "")]),
        (r#"let a; ({ a = /[}]/ } = {});"#, vec![("[}]", "")]),
        (r#"let a = [/[[]/, /x/];"#, vec![("[[]", ""), ("x", "")]),
    ] {
        let actual = literal_spellings(source);
        let expected: Vec<_> = expected
            .iter()
            .map(|&(b, f)| (b.to_owned(), f.to_owned()))
            .collect();
        assert_eq!(actual, expected, "{source}");
        let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
        assert!(load_artifact(artifact.bytes()).is_ok(), "{source}");
    }

    assert_eq!(
        literal_spellings("/a/\n\\u0067;"),
        vec![("a".to_owned(), "".to_owned())],
    );
    let program = compile_script_for_profile("let n = 12; n /= 3; n / 2;", PROFILE).unwrap();
    assert_eq!(
        program
            .ops()
            .iter()
            .filter(|op| matches!(op, Op::Binary(Binary::Divide)))
            .count(),
        2
    );
}

#[test]
fn dormant_literals_are_checked_during_source_admission() {
    for (source, error) in [
        ("if (false) /a/gg;", CompileError::RegExpSyntax),
        ("if (false) /a/z;", CompileError::RegExpSyntax),
        (r"if (false) /a/\u0067;", CompileError::RegExpSyntax),
        (r"if (false) /a/i\u{67};", CompileError::RegExpSyntax),
        (r"/(?=a)/ \u0067;", CompileError::RegExpUnsupported),
        ("function f(){return /(/;}", CompileError::RegExpSyntax),
        ("function f(){return /[a/;}", CompileError::RegExpSyntax),
        ("if (false) /a/v;", CompileError::RegExpUnsupported),
        ("if (false) /(?=x)/;", CompileError::RegExpUnsupported),
        ("if (false) /(?<n>/;", CompileError::RegExpUnsupported),
    ] {
        assert_eq!(
            compile_script_for_profile(source, PROFILE).unwrap_err(),
            error,
            "{source}"
        );
    }
    assert!(matches!(
        compile_script_for_profile("/a/;", ScriptProfile::AssignmentPatterns),
        Err(CompileError::Unsupported)
    ));
}

#[test]
fn verifier_checks_opcode_fields_even_in_dead_and_dormant_code() {
    let artifact =
        compile_artifact_for_profile("function f() { if (false) /a/ig; }", PROFILE).unwrap();
    let bytes = artifact.bytes();
    let immediate = [0x8c, 1, 0, 0, 0, 2, b'a', 0, b'i', 0, b'g', 0];
    let offset = bytes
        .windows(immediate.len())
        .position(|part| part == immediate)
        .unwrap();
    assert_eq!(&bytes[..20], b"PIGIRON\0\x02\0\x2b\0\x01\0\0\0\0\0\0\0");

    for (index, byte, error) in [
        (1, 0, WireError::Format),
        (4, 0xff, WireError::Bounds),
        (5, 9, WireError::Bounds),
        (6, b'\n', WireError::Format),
        (6, b'/', WireError::Format),
        (6, b'\\', WireError::Format),
        (10, b'i', WireError::Format),
        (10, b'v', WireError::Incompatible),
    ] {
        let mut invalid = bytes.to_vec();
        invalid[offset + index] = byte;
        assert_eq!(
            load_artifact(&invalid).unwrap_err(),
            error,
            "{index} {byte}"
        );
    }
    let mut predecessor = bytes.to_vec();
    predecessor[10] = 42;
    assert_eq!(
        load_artifact(&predecessor).unwrap_err(),
        WireError::Incompatible
    );
}
