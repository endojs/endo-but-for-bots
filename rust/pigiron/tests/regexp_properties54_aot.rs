//! Source and Code admission for the native RegExp property profile.
use pigiron::{
    compiler::{compile_script_for_profile, CompileError, Op},
    program_wire::{compile_artifact_for_profile, load_artifact, ScriptProfile, WireError},
};

const PROFILE: ScriptProfile = ScriptProfile::RegExpProperties54;
const PREDECESSOR: ScriptProfile = ScriptProfile::ArrayReduction53;

#[test]
fn dormant_property_literal_keeps_its_spelling_and_is_reverified() {
    let body = r"[\p{scx=Hira}\P{Ll}-]";
    let flags = "ui";
    let source = format!("function dormant() {{ if (false) return /{body}/{flags}; }}");
    let bytes = compile_artifact_for_profile(&source, PROFILE).unwrap();
    let program = load_artifact(bytes.bytes()).unwrap();
    let spelling = program
        .functions()
        .iter()
        .flat_map(|function| &function.ops)
        .find_map(|op| match op {
            Op::RegExpLiteral(literal) => Some((literal.body(), literal.flags())),
            _ => None,
        })
        .expect("verified dormant literal");
    assert_eq!(String::from_utf16(spelling.0).unwrap(), body);
    assert_eq!(String::from_utf16(spelling.1).unwrap(), flags);

    let alias: Vec<_> = "Hira".encode_utf16().flat_map(u16::to_le_bytes).collect();
    let offset = bytes
        .bytes()
        .windows(alias.len())
        .position(|window| window == alias)
        .unwrap();
    let mut malformed = bytes.bytes().to_vec();
    malformed[offset] = b'h';
    assert_eq!(load_artifact(&malformed).unwrap_err(), WireError::Format);

    let mut relabeled = bytes.bytes().to_vec();
    relabeled[10] = 53;
    assert_eq!(
        load_artifact(&relabeled).unwrap_err(),
        WireError::Incompatible
    );
    assert_eq!(
        compile_script_for_profile(&source, PREDECESSOR).unwrap_err(),
        CompileError::RegExpUnsupported
    );
}

#[test]
fn dormant_property_errors_follow_flag_and_class_grammar() {
    for (pattern, flags, error) in [
        (r"\p{}", "u", CompileError::RegExpSyntax),
        (r"\p{sc=Hira=}", "u", CompileError::RegExpSyntax),
        (
            r"\p{Script_Extensions=Hiragana}",
            "",
            CompileError::RegExpSyntax,
        ),
        (r"\p{Alphabetic=Yes}", "u", CompileError::RegExpSyntax),
        (r"\p{RGI_Emoji}", "u", CompileError::RegExpSyntax),
        (r"\p{\u0041ny}", "u", CompileError::RegExpSyntax),
        (r"\p{sc= Hira}", "u", CompileError::RegExpSyntax),
        (r"[\p{sc=Hrkt}-a]", "u", CompileError::RegExpSyntax),
        (r"[a-\P{sc=Hrkt}]", "u", CompileError::RegExpSyntax),
        (r"\p{}", "v", CompileError::RegExpUnsupported),
        (r"\p{Any}", "uu", CompileError::RegExpSyntax),
    ] {
        let source = format!("if (false) /{pattern}/{flags};");
        assert_eq!(
            compile_script_for_profile(&source, PROFILE).unwrap_err(),
            error,
            "{source}"
        );
    }
}
