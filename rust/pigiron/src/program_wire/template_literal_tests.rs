use super::*;
use crate::compiler::CompileError;

const PROFILE: ScriptProfile = ScriptProfile::TemplateLiterals;

fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

#[test]
fn template_literal_source_goals_and_escape_units() {
    let source = concat!(
        "(tag)`a\r\nb\\\rc\u{2028}\u{2029}${({x: `b${12 / 3}d`}).x /* } */}",
        "\\x${0}\\u{000000000000D800}${1}\\u{110000}${2}\\u{1f9ea}`;",
    );
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    let program = load_artifact(artifact.bytes()).unwrap();
    let site = program
        .ops()
        .iter()
        .position(|op| matches!(op, Op::TemplateObject(_)))
        .unwrap();
    let offset = program.template_site_offset(0, site).unwrap();
    assert_eq!(
        program.template_at_offset(0, offset).unwrap(),
        [
            (
                Some(units("a\nbc\u{2028}\u{2029}")),
                units("a\nb\\\nc\u{2028}\u{2029}")
            ),
            (None, units("\\x")),
            (Some(vec![0xd800]), units("\\u{000000000000D800}")),
            (None, units("\\u{110000}")),
            (Some(units("🧪")), units("\\u{1f9ea}")),
        ]
    );
    assert_eq!(program.template_at_offset(0, offset + 1), None);
    assert_eq!(program.template_site_offset(0, site + 1), None);
    assert_eq!(program.template_site_offset(u32::MAX, site), None);
}

#[test]
fn template_literal_early_errors_are_certified_and_precede_lowering() {
    for source in [
        "if (false) { `ok${1}bad\\8`; }",
        "`unterminated",
        "`empty${}`",
        "`unfinished${1",
        "`operator${1 +}`",
        "t?.`p`",
        "t?.x\n`p`",
        "t?.[0].x`p`",
        "t?.(0)`p`",
        "new t?.x`p`",
        "(`p`) += 1",
        "++(t`p`)",
        "t()`p`--",
        "([ (`p`) ] = [])",
    ] {
        let result = compile_script_for_profile(source, PROFILE);
        assert_eq!(result, Err(CompileError::TemplateSyntax), "{source}");
    }
    assert_eq!(
        compile_script_for_profile("(t?.x)`p`", PROFILE),
        Err(CompileError::Unsupported)
    );
    assert_eq!(
        compile_script_for_profile("`a${/`/}b`", PROFILE),
        Err(CompileError::Unsupported)
    );
    assert_eq!(
        compile_script_for_profile("`p`", ScriptProfile::PromiseCombinators),
        Err(CompileError::Unsupported)
    );
    for source in [
        "(0)`p${0}`",
        "tag\n`p`",
        "tag()`p``q`",
        "((tag.f))`p`",
        "tag`p`.x = 0",
        "(new tag`hi`(3)).result",
        "`a${1?.3:4}b`",
        "for (`a${0 in obj, 1}`; false;) {}",
        "function* f() { return `a${yield}b${yield `c`}d`; }",
    ] {
        let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
        load_artifact(artifact.bytes()).unwrap();
    }
}

#[test]
fn template_literal_opcode_metadata_and_bounds() {
    let profile = ScriptProfile::PromiseCombinators;
    let template = [0x70, 1, 0, 0, 0, 255, 255, 255, 255, 0, 0, 0, 0];
    let raw = instructions::text_key(units("raw").into_iter());
    let number = [1_u8; 9];
    let table = [&raw[..], &number[..]];
    assert_eq!(
        decode_code(&template, &table, &mut 3, PROFILE).unwrap(),
        (
            vec![Op::TemplateObject(vec![(None, units("raw"))])],
            vec![0]
        )
    );
    assert_eq!(
        decode_code(&template, &table, &mut 2, PROFILE),
        Err(WireError::Bounds)
    );
    for bytes in [&[0x6e][..], &[0x6f, 2, 0, 0, 0], &template] {
        assert_eq!(
            decode_code(bytes, &table, &mut 3, profile),
            Err(WireError::Incompatible)
        );
    }
    for (at, malformed, expected) in [
        (1, 0u32, WireError::Format),
        (1, 1023, WireError::Bounds),
        (1, u32::MAX, WireError::Bounds),
        (5, 1, WireError::Format),
        (5, 2, WireError::Format),
        (9, 1, WireError::Format),
        (9, u32::MAX, WireError::Format),
    ] {
        let mut bytes = template;
        bytes[at..at + 4].copy_from_slice(&malformed.to_le_bytes());
        assert_eq!(decode_code(&bytes, &table, &mut 6, PROFILE), Err(expected));
    }
    assert_eq!(
        decode_code(&template[..template.len() - 1], &table, &mut 6, PROFILE),
        Err(WireError::Format)
    );
    for (n, expected) in [(1_u32, WireError::Format), (513, WireError::Bounds)] {
        let mut bytes = vec![0x6f];
        bytes.extend(n.to_le_bytes());
        assert_eq!(decode_code(&bytes, &table, &mut 0, PROFILE), Err(expected));
    }
}

#[test]
fn template_literal_branch_cannot_land_inside_site_operands() {
    use super::spread_tests::{fixture_for_profile, offset};
    let (mut bytes, code, ops) = fixture_for_profile("true ? tag`a` : tag`b`;", PROFILE);
    assert_eq!(&bytes[8..20], &[1, 0, 30, 0, 1, 0, 0, 0, 255, 255, 255, 63]);
    let branch = offset(&ops, |op| matches!(op, Op::JumpIfFalse(_)));
    let site = offset(&ops, |op| matches!(op, Op::TemplateObject(_)));
    assert_eq!(&bytes[code + site..code + site + 5], &[0x70, 1, 0, 0, 0]);
    bytes[code + branch + 1..code + branch + 5].copy_from_slice(&((site + 1) as u32).to_le_bytes());
    assert_eq!(load_artifact(&bytes), Err(WireError::ControlFlow));
}

#[test]
fn template_literal_source_bounds_account_for_enclosing_operands() {
    for (tag, max) in [("", 512), ("tag", 1022)] {
        let widest = format!("{tag}`{}`", "${0}".repeat(max - 1));
        let artifact = compile_artifact_for_profile(&widest, PROFILE).unwrap();
        load_artifact(artifact.bytes()).unwrap();
        let with_prefix = format!("0 + (0 + ({widest}))");
        assert!(matches!(
            compile_artifact_for_profile(&with_prefix, PROFILE),
            Err(ProgramError::Wire(WireError::Bounds))
        ));
        let too_many = format!("{tag}`{}`", "${0}".repeat(max));
        assert_eq!(
            compile_script_for_profile(&too_many, PROFILE),
            Err(CompileError::SourceLimit)
        );
    }
}

#[test]
fn template_literal_join_checks_types_and_captures_only_retained_strings() {
    use Op::*;
    let mut ops = vec![
        EnterScope(vec![]),
        String(units("a")),
        Bool(true),
        JumpIfFalse(6),
        String(units("left")),
        Jump(7),
        String(units("right")),
        Dup,
        TemplateConcat(2),
        ReturnFunction,
    ];
    let verify = |ops: &[Op]| {
        protected_flow::verify(
            ops,
            &[],
            &[],
            protected_flow::FunctionContext {
                public_class_elements: false,
                private_lexical_scopes: None,
                index: 1,
                functions: 1,
                is_async: false,
                is_generator: false,
                has_templates: true,
                has_patterns: true,
                has_assignment_patterns: false,
                has_spread: true,
                has_object_rest_spread: true,
                has_object_methods: true,
                has_base_classes: false,
                has_derived_classes: false,
                derived_receiver: false,
                has_home: false,
                formals: None,
                parameters: &[],
            },
            None,
            &mut protected_flow::MAX_STATES.clone(),
        )
    };
    verify(&ops).unwrap();
    ops[4] = Number(3.0);
    assert!(matches!(verify(&ops), Err(WireError::ControlFlow)));
    ops[4] = String(units("left"));
    ops[7] = Dup2;
    ops.insert(8, Pop);
    verify(&ops).unwrap();

    let source = "async function f(a, b) { try { return `a${a}b${await b}c`; } finally {} }";
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    let program = load_artifact(artifact.bytes()).unwrap();
    let await_pc = program.functions()[0]
        .ops
        .iter()
        .position(|op| *op == Await)
        .unwrap();
    let site = program.await_site(1, await_pc).unwrap();
    assert_eq!(site.string_operands, [0, 1, 2]);
    assert_eq!(site.operand_count, 3);
}
