use pigiron::compiler::{ClassName, ClassRole, ExpressionOperandKind, Op, ScriptProfile};
use pigiron::program_wire::{compile_artifact_for_profile, load_artifact};

const PROFILE: ScriptProfile = ScriptProfile::BaseClasses;

fn hex(text: &str) -> Vec<u8> {
    let text: String = text.chars().filter(|ch| !ch.is_whitespace()).collect();
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).unwrap())
        .collect()
}

const DEFAULT_ARTIFACT: &str = "
50 49 47 49 52 4f 4e 00 01 00 20 00 01 00 00 00
ff ff ff ff 85 00 00 00 86 04 f5 5e f1 79 24 dc
97 9b 35 b0 0d 3c 8e 17 4d c4 7f c1 10 fa c8 17
99 a0 7a 4e ad 8a b6 1d 04 00 00 00 00 00 00 00
3c 00 00 00 02 00 00 00 00 00 00 00 22 00 00 00
00 00 00 00 00 00 01 00 00 00 00 00 00 00 00 00
00 00 00 00 22 00 00 00 0f 00 00 00 00 00 00 00
00 00 01 00 00 00 00 10 00 00 00 00 00 00 00 00
04 00 00 00 00 00 00 00 31 00 00 00 3e 00 00 00
00 00 00 00 00 00 00 00 00 71 1f 00 00 00 01 00
00 00 00 00 00 00 00 00 00 00 00 74 2e 2f 3e 00
00 00 00 00 00 00 00 00 00 00 00 10 31";

#[test]
fn native_artifacts_match_the_registry() {
    for (source, profile, source_digest, code_digest) in [
        (
            "1;",
            ScriptProfile::Uint8ArrayIteration,
            "e9cdfcbb69b4cc2ace5a1bd7fe24e43818d0f7a9e9ec2c88a82e6ece6414f34b",
            "c0a1b0a5da9a626c0721f04d4affc6fb64fd832d2173d142b39c511ef1307c36",
        ),
        (
            "1;",
            PROFILE,
            "1874606893490852b7aa214dee961d92673a4aa1e716ee75ac26c74f02d86db6",
            "d391d6048d0f1e34ad3f1bd254324ee8e90b0dcdfdcbf3d607990488d2dfcd13",
        ),
        (
            "(class {});",
            PROFILE,
            "8604f55ef17924dc979b35b00d3c8e174dc47fc110fac81799a07a4ead8ab61d",
            "f74397978dd9bd51d80607921c17da18645249a13d1f31ea78acc93371c5876f",
        ),
        (
            "(class { ['m']() {} });",
            PROFILE,
            "1b868660a5d8f696d1c6a56d7c49b523ead722b72fd92790ef35afcfbe80c124",
            "4c3e8b0f14f70eb83a5854c54f521487d16dbb8afed1a9cd5621f8a750943b2d",
        ),
        (
            "(class { constructor() {} });",
            PROFILE,
            "d69a60d95621514be4613b13895ae37bb8183c3a88bc6d19d7c73d4305011af2",
            "8d222904c25d2d558e39b3d2c0a15355f9cfd99b9e114d42eb16d3fac84630fa",
        ),
    ] {
        let artifact = compile_artifact_for_profile(source, profile).unwrap();
        assert_eq!(&artifact.bytes()[24..56], hex(source_digest), "{source}");
        assert_eq!(artifact.identity().as_slice(), hex(code_digest), "{source}");
        assert_eq!(
            load_artifact(artifact.bytes()).unwrap().identity(),
            Some(artifact.identity()),
            "{source}"
        );
        if source == "(class {});" {
            assert_eq!(artifact.bytes(), hex(DEFAULT_ARTIFACT));
        }
    }
}

#[test]
fn role_and_default_constructor_bytes_are_checked_before_dispatch() {
    let valid = hex(DEFAULT_ARTIFACT);
    let program = load_artifact(&valid).unwrap();
    assert_eq!(
        program.functions()[0].class_role,
        Some(ClassRole::DefaultConstructor)
    );
    assert!(matches!(
        program.class_site_at_offset(0, 13),
        Some((1, Op::ClassBegin { constructor: 1, .. }))
    ));
    for (index, replacement) in [
        (10, 31),                // header profile
        (19, 127),               // header mask
        (119, 0),                // missing role
        (119, 0x18),             // conflicting roles
        (119, 0x90),             // reserved flag
        (154, 0x71),             // nonboundary ClassEnd offset
        (158, 0),                // entry zero
        (166, 3),                // name mode
        (167, 1),                // stray inferred key
        (valid.len() - 2, 0x11), // Null in default constructor body
    ] {
        let mut bytes = valid.clone();
        bytes[index] = replacement;
        assert!(load_artifact(&bytes).is_err(), "offset {index}");
    }
}

#[test]
fn suspensions_retain_private_literal_key_and_nested_class_progress() {
    let source = "(function* () { return { [Symbol('k')]: class Outer {
        x() {}
        [(class Inner { [yield 1]() {} })]() {}
    } }; });";
    // A named value leaves the pending literal key untouched as well.
    let named = compile_artifact_for_profile(source, PROFILE).unwrap();
    let source = source.replace("class Outer", "class");
    let computed = compile_artifact_for_profile(&source, PROFILE).unwrap();
    for (artifact, is_computed) in [(named, false), (computed, true)] {
        let program = load_artifact(artifact.bytes()).unwrap();
        let (index, function) = program
            .functions()
            .iter()
            .enumerate()
            .find(|(_, f)| f.is_generator)
            .unwrap();
        let pc = function.ops.iter().position(|op| *op == Op::Yield).unwrap();
        let layout = program.generator_site(index + 1, pc).unwrap();
        assert_eq!(layout.active_classes.len(), 2);
        assert_eq!(layout.active_classes[0].next_member, 1);
        assert_eq!(layout.active_classes[1].next_member, 0);
        assert_eq!(layout.active_classes[0].operand_floor, 2);
        assert_eq!(layout.active_classes[1].operand_floor, 2);
        assert_eq!(
            layout.active_classes[1].scope_depth,
            layout.active_classes[0].scope_depth + 1
        );
        assert_eq!(
            layout.expression_operands,
            [(1, ExpressionOperandKind::PropertyKey)]
        );
        assert_eq!(
            matches!(
                function.ops[layout.active_classes[0].opener],
                Op::ClassBegin {
                    name: ClassName::Computed,
                    ..
                }
            ),
            is_computed
        );
    }
}
