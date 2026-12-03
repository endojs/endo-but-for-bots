use super::*;

fn function_flags_offset(bytes: &[u8]) -> usize {
    let mut reader = Reader(&bytes[56..]);
    reader.section().unwrap();
    let mut entries = reader.section().unwrap();
    let entries_end = bytes.len() - reader.0.len();
    assert_eq!(entries.u32().unwrap(), 2);
    entries.u32().unwrap();
    let script_len = entries.u32().unwrap() as usize;
    entries.take(12).unwrap();
    protection::WireProtection::read(&mut entries, script_len).unwrap();
    assert_eq!(entries.u32().unwrap(), script_len as u32);
    entries.u32().unwrap();
    entries.take(10).unwrap();
    entries_end - entries.0.len()
}

#[test]
fn named_async_expression_admission_and_wire_flags_are_profile_bound() {
    let profile = ScriptProfile::NamedAsyncFunctions52;
    let source = r"const f = async function \u0073elf(step = self) { await 0; return step; };";
    assert!(matches!(
        compile_artifact_for_profile(source, ScriptProfile::TypedArraySet51),
        Err(ProgramError::Compile(CompileError::Unsupported))
    ));
    let artifact = compile_artifact_for_profile(source, profile).unwrap();
    assert_eq!(&artifact.bytes()[8..20], &NAMED_ASYNC_FUNCTIONS_HEADER);
    let program = load_artifact(artifact.bytes()).unwrap();
    let [entry] = program.functions() else {
        panic!("expected one async expression");
    };
    assert!(entry.is_async && entry.has_self_binding);
    assert!(!entry.is_generator && !entry.is_arrow);
    assert_eq!(String::from_utf16(&entry.name).unwrap(), "self");

    let mut prior_profile = artifact.bytes().to_vec();
    prior_profile[8..20].copy_from_slice(&TYPED_ARRAY_SET_HEADER);
    assert!(matches!(
        load_artifact(&prior_profile),
        Err(WireError::Format)
    ));

    let flags_offset = function_flags_offset(artifact.bytes());
    let flags = Reader(&artifact.bytes()[flags_offset..]).u16().unwrap();
    assert_eq!(flags & (ASYNC_FLAG | SELF_FLAG), ASYNC_FLAG | SELF_FLAG);
    for incompatible in [ARROW_FLAG, METHOD_FLAG, EXPLICIT_CONSTRUCTOR_FLAG] {
        let mut invalid = artifact.bytes().to_vec();
        invalid[flags_offset..flags_offset + 2]
            .copy_from_slice(&(flags | incompatible).to_le_bytes());
        assert!(matches!(load_artifact(&invalid), Err(WireError::Format)));
    }

    for source in ["async function declared() {}", "(async function () {});"] {
        let artifact = compile_artifact_for_profile(source, profile).unwrap();
        let mut invalid = artifact.bytes().to_vec();
        let flags_offset = function_flags_offset(&invalid);
        assert_eq!(Reader(&invalid[flags_offset..]).u16().unwrap(), ASYNC_FLAG);
        invalid[flags_offset..flags_offset + 2]
            .copy_from_slice(&(ASYNC_FLAG | SELF_FLAG).to_le_bytes());
        assert!(matches!(load_artifact(&invalid), Err(WireError::Format)));
    }
}

#[test]
fn named_async_expression_binding_checks_use_decoded_identifiers() {
    for source in [
        "(async function await() {});",
        r"(async function a\u0077ait() {});",
        r"(async function e\u0076al() {});",
        "(async function arguments() {});",
        r"void \u0061sync function named() {};",
    ] {
        assert!(
            matches!(
                compile_artifact_for_profile(source, ScriptProfile::NamedAsyncFunctions52),
                Err(ProgramError::Compile(CompileError::BindingSyntax))
            ),
            "{source}"
        );
    }
}
