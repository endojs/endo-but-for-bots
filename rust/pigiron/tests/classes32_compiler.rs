use pigiron::{
    compiler::{compile_script_for_profile, ClassName, ClassRole, CompileError, Op, ScriptProfile},
    program_wire::{compile_artifact_for_profile, load_artifact},
};

const PROFILE: ScriptProfile = ScriptProfile::BaseClasses;

#[test]
fn matches_the_native_class_abi_fixtures() {
    for (source, profile, source_sha, code_sha) in [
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
        let artifact = compile_artifact_for_profile(source, profile)
            .unwrap_or_else(|error| panic!("{source}: {error:?}"));
        let hex = |bytes: &[u8]| {
            bytes
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
        };
        assert_eq!(hex(&artifact.bytes()[24..56]), source_sha, "{source}");
        assert_eq!(hex(&artifact.identity()), code_sha, "{source}");
        let verified = load_artifact(artifact.bytes()).unwrap();
        assert_eq!(verified.profile(), profile, "{source}");
    }
}

#[test]
fn reserves_the_constructor_and_keeps_the_enclosing_key_context() {
    let source = "
        ({
            method() {
                class C {
                    static [super.key]() {}
                    constructor(x = () => super.parameter) { return super.body; }
                    static() {}
                    *['constructor']() { yield 1; }
                    static async constructor() { await x; }
                    get 2() {}
                    set 2(v) {}
                }
                return C;
            }
        });
    ";
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    let verified = load_artifact(artifact.bytes()).unwrap();
    let functions = verified.functions();
    assert_eq!(
        functions[1].class_role,
        Some(ClassRole::ExplicitConstructor)
    );
    assert!(functions[1].method.is_none());
    assert_eq!(functions[1].formals.unwrap().arity, 0);
    assert_eq!(functions[2].class_role, Some(ClassRole::Member));
    assert!(functions[3].inherits_home);
    assert!(functions[1].ops.contains(&Op::SuperGet(0)));
    assert!(functions[0].ops.contains(&Op::SuperGet(0)));
    assert!(functions[0].ops.windows(2).any(|pair| matches!(
        pair,
        [
            Op::ClassKey,
            Op::ClassMethod {
                function: 3,
                is_static: true,
                key: None
            }
        ]
    )));
    assert!(
        matches!(&functions[0].ops[0], Op::InstantiateBody(bindings, _, _)
        if bindings.iter().any(|binding| binding.name == "C" && binding.mutable))
    );
}

#[test]
fn infers_only_direct_anonymous_definitions_at_named_evaluation_sites() {
    let source = "
        let variable = (class {});
        var target;
        target ??= (class {});
        target = class Named {};
        target.property = class {};
        let [binding = class {}] = [];
        function f(formal = class {}) {}
        ({ '': class {}, __proto__: (class {}), ['__proto__']: (class {}), x: (0, class {}) });
    ";
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    let verified = load_artifact(artifact.bytes()).unwrap();
    let modes: Vec<_> = verified
        .ops()
        .iter()
        .filter_map(|op| match op {
            Op::ClassBegin { binding, name, .. } => Some((binding.as_deref(), name.clone())),
            _ => None,
        })
        .collect();
    let inferred = |name: &str| ClassName::Inferred(name.encode_utf16().collect());
    assert_eq!(
        modes,
        [
            (None, inferred("variable")),
            (None, inferred("target")),
            (Some("Named"), ClassName::Binding),
            (None, ClassName::Binding),
            (None, inferred("binding")),
            (None, inferred("")),
            (None, ClassName::Binding),
            (None, ClassName::Computed),
            (None, ClassName::Binding),
        ]
    );
    assert!(verified.functions().iter().any(|function| {
        function.ops.iter().any(|op| {
            matches!(op, Op::ClassBegin { binding: None, name, .. } if *name == inferred("formal"))
        })
    }));
}

#[test]
fn reports_class_early_errors_and_leaves_independent_syntax_gated() {
    for source in [
        "class {}",
        "if (true) class C {}",
        "class eval {}",
        "class C { constructor() {} 'constructor'() {} }",
        "class C { constructor(x = 0) { 'use strict'; } }",
        "class C { constructor(a, a) {} }",
        "class C { get constructor() {} }",
        "class C { set constructor(x) {} }",
        "class C { *constructor() {} }",
        "class C { async constructor() {} }",
        "class C { async *constructor() {} }",
        "class C { static 'prototype'() {} }",
        "class C { static async *prototype() {} }",
        "class C { constructor() { return; super(); } }",
        "class C { m() { function f() { return super.x; } } }",
        "class C { get m(x) {} }",
        "class C { set m(...x) {} }",
        r"class C { st\u0061tic m() {} }",
        r"class C { \u0061sync *m() {} }",
    ] {
        assert_eq!(
            compile_script_for_profile(source, PROFILE),
            Err(CompileError::ClassSyntax),
            "{source}"
        );
    }
    for source in [
        "class C extends B {}",
        "class C { field = 1; }",
        "class C { static {} }",
        "class C { #field; }",
        "class C { async *m() {} }",
        "class C { constructor() { return new.target; } }",
    ] {
        assert_eq!(
            compile_script_for_profile(source, PROFILE),
            Err(CompileError::Unsupported),
            "{source}"
        );
    }
    assert_eq!(
        compile_script_for_profile("class C {}", ScriptProfile::Uint8ArrayIteration),
        Err(CompileError::Unsupported)
    );
}

#[test]
fn retains_roles_and_relocates_class_intervals_across_dead_code_hoists_and_switch_clauses() {
    for source in [
        "function f() { return; class Dead {} }",
        "function f() { do { return; } while (class Dead {}); }",
        "{ let x = class { ['m']() {} }; function hoisted() {} }",
        "switch (value) { case class Q {}: class C { [key()]() {} } break; default: }",
        "function* f() { return { [outer]: class { [(class { [yield 1]() {} }).name]() {} } }; }",
    ] {
        let artifact = compile_artifact_for_profile(source, PROFILE)
            .unwrap_or_else(|error| panic!("{source}: {error:?}"));
        load_artifact(artifact.bytes()).unwrap_or_else(|error| panic!("{source}: {error:?}"));
    }
}

#[test]
fn escaped_contextual_names_require_a_field_boundary_before_the_next_element() {
    for (name, next) in [
        (r"ge\u{74}", "value() {}"),
        (r"se\u{74}", "['value'] = 1;"),
        (r"st\u0061tic", "*value() { yield 1; }"),
        (r"st\u0061tic", "value;"),
    ] {
        for static_prefix in ["", "static "] {
            for source in [
                format!("class C {{ {static_prefix}{name}\n{next} }}"),
                format!("(class {{ {static_prefix}{name} /*\n*/ {next} }});"),
            ] {
                assert_eq!(
                    compile_script_for_profile(&source, PROFILE),
                    Err(CompileError::Unsupported),
                    "{source}"
                );
            }
        }
    }
    for name in [r"ge\u{74}", r"se\u{74}", r"st\u0061tic", r"as\u0079nc"] {
        for source in [
            format!("class C {{ {name} value() {{}} }}"),
            format!("(class {{ static {name} value() {{}} }});"),
        ] {
            assert_eq!(
                compile_script_for_profile(&source, PROFILE),
                Err(CompileError::ClassSyntax),
                "{source}"
            );
        }
        let source = format!("class C {{ {name}() {{}} }}");
        assert!(
            compile_artifact_for_profile(&source, PROFILE).is_ok(),
            "{source}"
        );
    }
}
