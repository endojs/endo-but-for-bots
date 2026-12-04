use pigiron::{
    compiler::{Binary, CompileError, Op, UpdateMode},
    program_wire::{compile_artifact_for_profile, load_artifact, ProgramError, ScriptProfile},
};

const PROFILE: ScriptProfile = ScriptProfile::Bindings;

#[test]
fn binding_rest_cannot_carry_an_initializer() {
    for source in [
        "if (false) { let [...x = []] = []; }",
        "for (var [...[x] = []] = []; false;) {}",
        "for (const [...{x} = {}] of []) {}",
        "try {} catch ([...x = []]) {}",
        "function f([...[x] = []] = []) {}",
        "const f = function ([...{x} = {}]) {};",
        "const f = ([...x = []]) => x;",
        "const f = async ([...[x] = []]) => x;",
        "({ f([...{x} = {}]) {} });",
        "function f(...x = []) {}",
        "const f = (...[x] = []) => x;",
    ] {
        for (profile, expected) in [
            (ScriptProfile::Json61, CompileError::Syntax),
            (ScriptProfile::Proxy62, CompileError::BindingSyntax),
        ] {
            let result = compile_artifact_for_profile(source, profile).map(|_| ());
            assert!(
                matches!(&result, Err(ProgramError::Compile(error)) if *error == expected),
                "{profile:?}: {source}: {result:?}"
            );
        }
    }

    let class_method = "class C { m([...x = []]) {} }";
    for profile in [ScriptProfile::Json61, ScriptProfile::Proxy62] {
        let result = compile_artifact_for_profile(class_method, profile).map(|_| ());
        assert!(
            matches!(
                result,
                Err(ProgramError::Compile(CompileError::ClassSyntax))
            ),
            "{profile:?}: {class_method}: {result:?}"
        );
    }

    for source in [
        "let [...[x = 1]] = [];",
        "function f(...[x = 1]) {}",
        "const f = (...{0: x = 1}) => x;",
        "let x; [...x = []];",
        "let x; f(...x = []);",
    ] {
        compile_artifact_for_profile(source, ScriptProfile::Proxy62)
            .unwrap_or_else(|error| panic!("{source}: {error:?}"));
    }
}

#[test]
fn strict_declarators_prove_only_grammar_errors_at_binding_sites() {
    let profile = ScriptProfile::Json61;
    for source in [
        "var enum;",
        r"var \u0069mplements;",
        "let static = 1;",
        r"const { default: \u0065val } = object;",
        "if (false) { const missing; }",
        "const first = 1, second, third = 3;",
        "let [x];",
        "var {x};",
        "for (const x; ; ) {}",
        "for (let [x]; ; ) {}",
    ] {
        assert!(
            matches!(
                compile_artifact_for_profile(source, profile),
                Err(ProgramError::Compile(CompileError::BindingSyntax))
            ),
            "{source}"
        );
    }
    for source in [
        "const {default: x, eval: y} = {default: 1, eval: 2};",
        "let letValue; const obj = {static: 1}; obj.static;",
        "let await = 3; var async = 4;",
        "let x; var y; for (let v; false;) {}",
        "for (const x in {}) {}",
        "for (const [x] of []) {}",
        "async function f() { for await (const x of []) {} }",
        "const x\n= 1;",
    ] {
        compile_artifact_for_profile(source, profile)
            .unwrap_or_else(|error| panic!("{source}: {error:?}"));
    }
}

#[test]
fn strict_declaration_errors_keep_predecessor_diagnostics() {
    for source in [
        "let x; var x;",
        "let f; function f() {}",
        "function f() {} let f;",
        "{ let [a, a] = []; }",
        r"{ const a = 1; let \u0061; }",
        "{ function f() {} async function f() {} }",
        "{ async function f() {} if (false) { var f; } }",
        "function f(x) { return; let x; }",
        "function f() { return; let x; switch (0) { case 0: var x; } }",
        "try {} catch (e) { const e = 1; }",
        "try {} catch ({e}) { var e; }",
        "for (let x = 0, x = 1; false;) {}",
        "for (let x; false;) { var x; }",
        "for (const [x, x] of []) {}",
        "for (let x of []) { var x; }",
        "if (false) function f() {}",
        "if (true) {} else function f() {}",
        "while (false) async function f() {}",
        "do function f() {} while (false);",
        "for (;false;) function* f() {}",
        "outer: inner: function f() {}",
    ] {
        for (profile, expected) in [
            (ScriptProfile::Json61, CompileError::Syntax),
            (ScriptProfile::Proxy62, CompileError::BindingSyntax),
        ] {
            assert!(
                matches!(
                    compile_artifact_for_profile(source, profile),
                    Err(ProgramError::Compile(error)) if error == expected
                ),
                "{profile:?}: {source}"
            );
        }
    }
}

#[test]
fn strict_declarations_preserve_shadowing_and_hoisted_var() {
    for source in [
        "var x; { let x; function f() { var x; } }",
        "let x; { let x; } { let x; }",
        "x; if (false) { var x = 1; } var x;",
        "function f(x) { var x; function x() {} }",
        "{ function f() {} } { async function f() {} }",
        "if (false) (function f() {});",
        "if (false) (async function f() {});",
        "if (false) async\nfunction f() {}",
        "if (false) { function f() {} }",
        "switch (0) { case 0: function f() {} }",
        "try {} catch (e) { var e; { let e; } }",
        "for (let x of []) { { const x = 1; } }",
    ] {
        compile_artifact_for_profile(source, ScriptProfile::Proxy62)
            .unwrap_or_else(|error| panic!("{source}: {error:?}"));
    }
    assert!(matches!(
        compile_artifact_for_profile("let x; import('x'); let x;", ScriptProfile::Proxy62),
        Err(ProgramError::Compile(CompileError::Unsupported))
    ));
}

#[test]
fn body_tables_follow_source_order_and_select_the_last_function() {
    let artifact = compile_artifact_for_profile(
        "function f(p) {
            function p() { return 1; }
            if (false) { var z; }
            function q() {}
            function p() { return x; }
            let x = 3;
            return;
            var z, p, a;
        }
        var g = function self() { return self; };
        const anon = function () {};
        f(g);",
        PROFILE,
    )
    .unwrap();
    let program = load_artifact(artifact.bytes()).unwrap();
    assert_eq!(
        &artifact.bytes()[8..20],
        &[1, 0, 5, 0, 1, 0, 0, 0, 31, 0, 0, 0]
    );
    let Op::InstantiateBody(bindings, functions, vars) = &program.functions()[0].ops[0] else {
        panic!("missing body instantiation");
    };
    assert_eq!(bindings[0].name, "x");
    assert_eq!(functions, &[("q".into(), 3), ("p".into(), 4)]);
    assert_eq!(vars, &["z", "a"]);
    assert!(program.functions()[4].has_self_binding);
    assert_eq!(
        program.functions()[4].name,
        "self".encode_utf16().collect::<Vec<_>>()
    );
    assert!(!program.functions()[5].has_self_binding);
    assert_eq!(
        program.functions()[5].name,
        "anon".encode_utf16().collect::<Vec<_>>()
    );
    assert!(!program
        .ops()
        .iter()
        .any(|op| matches!(op, Op::DeclareGlobalFunction(_))));
}

#[test]
fn declarations_and_targets_are_checked_even_after_an_abrupt_statement() {
    for source in [
        "{ let v; if (false) { var v; } }",
        "function f(x) { return; let x; }",
        "function f() { return; let x; switch (0) { case 0: var x; } }",
        "for (let v; ; ) { var v; }",
        "try {} catch (e) { let e; }",
        "if (false) function f() {}",
    ] {
        assert!(
            matches!(
                compile_artifact_for_profile(source, PROFILE),
                Err(ProgramError::Compile(CompileError::Syntax))
            ),
            "{source}"
        );
    }
    for source in ["++f()", "eval++", "++arguments"] {
        assert!(
            matches!(
                compile_artifact_for_profile(source, PROFILE),
                Err(ProgramError::Compile(CompileError::AssignmentTargetSyntax))
            ),
            "{source}"
        );
    }
    assert!(matches!(
        compile_artifact_for_profile(
            "switch (1) { case 0: function f() {} default: var f; }",
            PROFILE
        ),
        Err(ProgramError::Compile(CompileError::SwitchSyntax))
    ));
    for source in [
        "{ f(); function f() {} }",
        "try {} catch (e) { var e; } finally { var v; }",
        "let x; function f() { var x; }",
        "for (var x = ('x' in {}); false; x++) {}",
        "for (var x = false ? 'x' in {} : 0; false; x++) {}",
    ] {
        assert!(
            compile_artifact_for_profile(source, PROFILE).is_ok(),
            "{source}"
        );
    }
    assert!(matches!(
        compile_artifact_for_profile("for (var x = 'x' in {};;) {}", PROFILE),
        Err(ProgramError::Compile(CompileError::Unsupported))
    ));
}

#[test]
fn update_and_relational_operators_round_trip_with_their_stack_effects() {
    let source = "var x = 1; x--; --(x); x\n++x; typeof missing++; if (0) { base()[key()]++; }
        try { 'x' in base() === x instanceof F; } finally { --base().x; }";
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    let program = load_artifact(artifact.bytes()).unwrap();
    let operations: Vec<_> = program
        .ops()
        .iter()
        .filter(|op| {
            matches!(
                op,
                Op::UpdateName(..) | Op::UpdateMember(_) | Op::Binary(_) | Op::Unary(_)
            )
        })
        .cloned()
        .collect();
    assert_eq!(
        operations,
        [
            Op::UpdateName(UpdateMode::PostfixDecrement, "x".into()),
            Op::UpdateName(UpdateMode::PrefixDecrement, "x".into()),
            Op::UpdateName(UpdateMode::PrefixIncrement, "x".into()),
            Op::UpdateName(UpdateMode::PostfixIncrement, "missing".into()),
            Op::Unary(pigiron::compiler::Unary::Typeof),
            Op::UpdateMember(UpdateMode::PostfixIncrement),
            Op::Binary(Binary::In),
            Op::Binary(Binary::Instanceof),
            Op::Binary(Binary::StrictEqual),
            Op::UpdateMember(UpdateMode::PrefixDecrement),
        ]
    );
    assert!(compile_artifact_for_profile(source, ScriptProfile::Exception).is_err());
}

fn section_after(bytes: &[u8], start: usize) -> usize {
    let length = u32::from_le_bytes(bytes[start..start + 4].try_into().unwrap()) as usize;
    start + 4 + length
}

#[test]
fn verifier_rejects_invalid_profile_five_operands() {
    let artifact = compile_artifact_for_profile(
        "function f() {} var x = function local() {}; if (true) x++;",
        PROFILE,
    )
    .unwrap();
    let bytes = artifact.bytes();
    let function_section = section_after(bytes, 56);
    let code_section = section_after(bytes, section_after(bytes, function_section));
    let prologue = code_section + 4;
    let update_mode = prologue
        + bytes[prologue..]
            .iter()
            .position(|byte| *byte == 0x3f)
            .unwrap()
        + 1;
    let self_function = function_section + 8 + 2 * 28;
    let conditional = prologue
        + bytes[prologue..]
            .iter()
            .position(|byte| *byte == 0x27)
            .unwrap();
    for (offset, replacement) in [
        (prologue, &[0x16][..]), // Replacing the body opener with a plain scope.
        (prologue + 1, &1025u32.to_le_bytes()),
        (prologue + 9, &1u32.to_le_bytes()), // Name disagrees with the hoisted function.
        (prologue + 13, &0u32.to_le_bytes()),
        (prologue + 13, &2u32.to_le_bytes()), // A self-binding expression cannot be hoisted.
        (update_mode, &[4]),
        (conditional + 1, &0u32.to_le_bytes()), // Branch to the prologue.
        (self_function + 10, &0u32.to_le_bytes()),
        (self_function + 18, &[8]),
    ] {
        let mut mutated = bytes.to_vec();
        mutated[offset..offset + replacement.len()].copy_from_slice(replacement);
        assert!(
            load_artifact(&mutated).is_err(),
            "accepted mutation at {offset}"
        );
    }
    let mut relabeled = bytes.to_vec();
    relabeled[10] = 4;
    relabeled[16] = 15;
    assert!(load_artifact(&relabeled).is_err());
}

#[test]
fn body_instantiation_is_a_protected_layout_opener() {
    let artifact = compile_artifact_for_profile(
        "async function f(p) {
            var x;
            while (p) {
                try { let y = await p; break; } finally { ++x; }
            }
        }",
        PROFILE,
    )
    .unwrap();
    let program = load_artifact(artifact.bytes()).unwrap();
    let ops = &program.functions()[0].ops;
    let await_pc = ops.iter().position(|op| *op == Op::Await).unwrap();
    let site = program.await_site(1, await_pc).unwrap();
    assert_eq!(site.scope_entries[0], 0);
    assert!(matches!(ops[0], Op::InstantiateBody(..)));
    assert_eq!(site.scope_entries.len(), 3);
    assert_eq!(site.active_regions.len(), 1);
    assert_eq!(program.destinations(1)[0].scope, 0);
    assert_eq!(program.destination_scope_depth(1, 0), Some(1));
}

#[test]
fn grants_require_a_fresh_matching_checkpoint() {
    use pigiron::{
        program_wire::{install_for_profile, resolve_for_profile},
        store::{MemoryStore, NextHead, Publication, Store, StoreGroup, BINDINGS_FORMAT},
    };

    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    let source = "var x;";
    let bindings = compile_artifact_for_profile(source, PROFILE).unwrap();
    let older = compile_artifact_for_profile("1;", ScriptProfile::Exception).unwrap();
    assert!(install_for_profile(&mut group, 1, &bindings, PROFILE).is_err());
    group.enable_bindings_format().unwrap();
    assert!(install_for_profile(&mut group, 1, &older, PROFILE).is_err());
    install_for_profile(&mut group, 1, &bindings, PROFILE).unwrap();
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "bindings".into(),
                format_version: BINDINGS_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[],
        ),
        Publication::Committed(_)
    ));
    let mut group = store.begin(Some("bindings")).unwrap();
    assert!(group.enable_exception_format().is_err());
    assert_eq!(
        resolve_for_profile(&mut group, 1, source, PROFILE)
            .unwrap()
            .identity(),
        Some(bindings.identity())
    );
}
