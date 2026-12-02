use pigiron::{
    compiler::{CompileError, Op},
    program_wire::{compile_artifact_for_profile, load_artifact, ProgramError, ScriptProfile},
};

const PROFILE: ScriptProfile = ScriptProfile::Bindings;

fn compile(source: &str) -> Vec<u8> {
    compile_artifact_for_profile(source, PROFILE)
        .unwrap_or_else(|error| panic!("{source}: {error:?}"))
        .bytes()
        .to_vec()
}

fn assert_compile_error(source: &str, expected: CompileError) {
    match compile_artifact_for_profile(source, PROFILE) {
        Err(ProgramError::Compile(actual)) => assert_eq!(actual, expected, "{source}"),
        Err(error) => panic!("{source}: {error:?}"),
        Ok(_) => panic!("compiled {source}"),
    }
}

#[test]
fn arrow_productions_preserve_calls_grouping_and_assignment_precedence() {
    let bytes = compile(
        r#"
        let async = function (x) { return x; };
        async((2 + 3));
        async
        (4);
        const f = ((async => async));
        let g;
        g = (a, b,) => c => a + b + c;
        const bare = () => ({ "k": async a => await a });
        const r = () => { let x = 1; var y = 2; return this; };
        let obj = {};
        obj.arrow = () => arguments;
        f(() => typeof arguments);
        (() => 1, 2);
        async
        a => a;
        "#,
    );
    let program = load_artifact(&bytes).unwrap();
    let functions = program.functions();
    assert_eq!(
        functions
            .iter()
            .map(|f| String::from_utf16(&f.name).unwrap())
            .collect::<Vec<_>>(),
        ["async", "f", "g", "", "bare", "k", "r", "", "", "", ""]
    );
    assert!(!functions[0].is_arrow);
    assert!(functions[1..]
        .iter()
        .all(|f| f.is_arrow && !f.has_self_binding));
    assert_eq!(functions[1].parameters, ["async"]);
    assert_eq!(functions[2].parameters, ["a", "b"]);
    assert_eq!(functions[3].parameters, ["c"]);
    assert!(functions[5].is_async);
    assert!(functions[5].ops.contains(&Op::Await));
    assert!(!functions[6].is_async);
    assert!(functions[6].ops.contains(&Op::This));
    assert!(functions[7].ops.contains(&Op::Load("arguments".into())));
    assert!(functions[8]
        .ops
        .contains(&Op::ResolveTypeof("arguments".into())));
    for (index, function) in functions.iter().enumerate().skip(1) {
        let Op::InstantiateBody(bindings, hoisted, vars) = &function.ops[0] else {
            panic!("missing body instantiation for function {index}");
        };
        assert!(hoisted.is_empty());
        if index == 6 {
            assert_eq!(bindings[0].name, "x");
            assert_eq!(vars, &["y"]);
        } else {
            assert!(bindings.is_empty() && vars.is_empty());
        }
        assert_eq!(function.ops.last(), Some(&Op::ReturnFunction));
    }
}

#[test]
fn restricted_productions_and_function_contexts_are_enforced() {
    for source in [
        "x\n=> x;",
        "(x)/*\r\n*/=> x;",
        "async x/*\u{2028}*/=> x;",
        "async/*\u{2029}*/(x) => x;",
        "async\n(...x) => x;",
        "async (...x)\n=> x;",
    ] {
        assert_compile_error(source, CompileError::Syntax);
    }
    for source in [
        "let f = (x + 1) => x;",
        "let f = ((x)) => x;",
        "let f = async (x.y) => x;",
        r"let f = \u0061sync (x) => x;",
        "let f = 1 + x => x;",
        "let f = x => {} + 1;",
        "let f = (...x,) => x;",
        "let f = ({x: o.p}) => 0;",
        "let f = ({...{x}}) => 0;",
        "let f = () => new.target;",
        "let f = () => super.x;",
        "async function f() { return () => await x; }",
        "while (true) { () => { break; }; }",
        "while (true) { () => { continue; }; }",
    ] {
        assert_compile_error(source, CompileError::Syntax);
    }
    for source in [
        "let f = (x, x) => x;",
        r"let f = async (x, \u0078) => x;",
        "let f = arguments => arguments;",
        "let f = (eval,) => eval;",
        "let f = yield => yield;",
        "let f = async (await) => 0;",
        "let f = async (x = await) => 0;",
        "async function f() { return (x = await value) => x; }",
        "async function f() { return (await) => 0; }",
        "let f = (x) => { return; let x; };",
        "let f = async x => { const x = 1; };",
        "let f = (x = 0, x) => x;",
        "let f = ([x], {x}) => x;",
        "let f = (...x) => { 'something'; 'use strict'; };",
    ] {
        assert_compile_error(source, CompileError::ArrowSyntax);
    }
    for source in [
        "let f = (x = 0) => x;",
        "let f = (...x) => x;",
        "let f = async ({x}, [a,,...b]) => x;",
        r"let f = (x = 0) => { 'use\x20strict'; };",
        "let f = (x = 0) => { ('use strict'); };",
        "let f = (x = 0) => { 'use strict' + ''; };",
        "function f() { return () => new.target; }",
    ] {
        assert_compile_error(source, CompileError::Unsupported);
    }
    for source in [
        "const f = await => await;",
        "const f = async => async;",
        r"const f = \u0061sync => async;",
        r"const f = async (\u0078,) => await x;",
        "const f = async /* no break */ x => await x;",
        "async/*\n*/x => x;", // A separate ordinary arrow starts after the line break.
        "const f = x /* no break */ => x;",
        "const f = x => x ? y => y : z => z;",
        "async function f() { return () => await; }",
        "function f() { return () => { return function () { return arguments; }; }; }",
    ] {
        compile(source);
    }
}

fn after_section(bytes: &[u8], start: usize) -> usize {
    let len = u32::from_le_bytes(bytes[start..start + 4].try_into().unwrap()) as usize;
    start + 4 + len
}

#[test]
fn verifier_rejects_forbidden_function_flags_and_hoisted_arrows() {
    // All entries have zero parameters and empty protected control tables.
    let bytes =
        compile("function hoisted() {} const a = () => 1, b = async () => { return 2; await 3; };");
    assert_eq!(&bytes[8..20], &[1, 0, 5, 0, 1, 0, 0, 0, 31, 0, 0, 0]);
    let function_records = after_section(&bytes, 56) + 8;
    let flag_offset = |id| function_records + id * 28 + 18;
    for (id, flags) in [0, 0, 4, 5].into_iter().enumerate() {
        assert_eq!(&bytes[flag_offset(id)..flag_offset(id) + 2], &[flags, 0]);
    }
    for (id, flags) in [
        (0, 4), // Script entry remains unflagged.
        (1, 4), // InstantiateBody cannot hoist an arrow.
        (2, 6), // Arrow plus expression self.
        (2, 8), // Unassigned flag.
        (3, 4), // Await is invalid without Async, even after ReturnFunction.
        (3, 7), // Async arrow plus expression self.
    ] {
        let mut modified = bytes.clone();
        modified[flag_offset(id)] = flags;
        assert!(load_artifact(&modified).is_err(), "function {id}: {flags}");
    }
    let mut earlier_profile = bytes;
    earlier_profile[10] = 4;
    earlier_profile[16] = 15;
    assert!(load_artifact(&earlier_profile).is_err());
    let mut earlier_artifact =
        compile_artifact_for_profile("function f() {}", ScriptProfile::Async)
            .unwrap()
            .bytes()
            .to_vec();
    let flags = after_section(&earlier_artifact, 56) + 8 + 28 + 18;
    earlier_artifact[flags] = 4;
    assert!(load_artifact(&earlier_artifact).is_err());
    assert!(compile_artifact_for_profile("const f = () => 1;", ScriptProfile::Async).is_err());
}
