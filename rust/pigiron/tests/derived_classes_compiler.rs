use pigiron::{
    compiler::{compile_script_for_profile, CompileError, ScriptProfile},
    program_wire::{compile_artifact_for_profile, load_artifact},
};

#[test]
fn predecessor_control_body_keeps_its_exact_shape() {
    let source = "1;";
    let previous = compile_artifact_for_profile(source, ScriptProfile::NewTarget).unwrap();
    let current = compile_artifact_for_profile(source, ScriptProfile::DerivedClasses).unwrap();
    assert_eq!(&previous.bytes()[56..], &current.bytes()[56..]);
    assert_eq!(
        &current.bytes()[8..20],
        &[2, 0, 34, 0, 1, 0, 0, 0, 0, 0, 0, 0]
    );
    assert_eq!(
        current.bytes()[24..56]
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>(),
        "b1150986838630578aeeda230bd579d0afb3bad2d281ddf9f01b8c4dd47d95a5"
    );
    assert_eq!(
        current
            .identity()
            .map(|byte| format!("{byte:02x}"))
            .concat(),
        "d62d0c91e26e3a1ffcae23acf7edfeb7de54a77139d1478d3c898b20cdf41008"
    );
}

#[test]
fn artifact_matches_registered_derived_default_vector() {
    let source = "(class extends null {});";
    let fixture = "
        50 49 47 49 52 4f 4e 00 02 00 22 00 01 00 00 00
        00 00 00 00 8b 00 00 00 98 1f 7e 30 a4 d2 82 cc
        98 72 1e de b6 dc 91 cd 47 d6 26 f5 62 ea 49 ec
        93 a7 dc a4 f1 62 30 97 04 00 00 00 00 00 00 00
        3c 00 00 00 02 00 00 00 00 00 00 00 28 00 00 00
        00 00 00 00 00 00 01 00 00 00 00 00 00 00 00 00
        00 00 00 00 28 00 00 00 0f 00 00 00 00 00 00 00
        00 00 01 00 00 00 00 90 00 00 00 00 00 00 00 00
        04 00 00 00 00 00 00 00 37 00 00 00 3e 00 00 00
        00 00 00 00 00 00 00 00 00 76 25 00 00 00 01 00
        00 00 00 00 00 00 00 00 00 00 00 24 00 00 00 11
        77 74 2e 2f 3e 00 00 00 00 00 00 00 00 00 00 00
        00 10 31";
    let fixture = fixture
        .split_ascii_whitespace()
        .map(|byte| u8::from_str_radix(byte, 16).unwrap())
        .collect::<Vec<_>>();
    let artifact = compile_artifact_for_profile(source, ScriptProfile::DerivedClasses).unwrap();
    assert_eq!(artifact.bytes(), fixture);
    assert_eq!(
        artifact
            .identity()
            .map(|byte| format!("{byte:02x}"))
            .concat(),
        "09ac6d36bbe17b6307079fa0192a42ca834f2f78aa8e941733ba07fabfea6d75"
    );
    assert_eq!(
        load_artifact(&fixture).unwrap().profile(),
        ScriptProfile::DerivedClasses
    );
    assert_eq!(
        compile_script_for_profile(source, ScriptProfile::NewTarget),
        Err(CompileError::Unsupported)
    );
}

#[test]
fn super_calls_inherit_only_the_derived_constructor_context() {
    for source in [
        "class C extends B { constructor(x = super()) {} }",
        "class C extends B { constructor() { return () => async () => super(...await x); } }",
        "class C extends B { constructor() { return class extends super() { [this.x]() {} }; } }",
        "async function f() { return class C extends (await x) { [await y]() {} }; }",
        "function* f() { return class C extends (yield x) { [yield y]() {} }; }",
        "class C extends B { constructor() { for (super[this.x] of y) {} } }",
        "class C extends B { constructor() { new (super())(); } }",
        "function f() { return; (class extends null {}); }",
        "class C extends B { constructor() { (class extends (delete super.x) {}); } }",
        "class C extends B { constructor() { super[delete super.x] = 1; } }",
        "class C extends B { constructor() { return {}; super[true ? a : b] = 1; } }",
        "class C extends B { constructor() { return {}; for (super[x] of y) {} } }",
        "class C extends B { constructor() { return () => ({ [key]: () => this }); } }",
    ] {
        let artifact = compile_artifact_for_profile(source, ScriptProfile::DerivedClasses)
            .unwrap_or_else(|error| panic!("{source}: {error:?}"));
        load_artifact(artifact.bytes()).unwrap();
    }

    for source in [
        "if (false) { super(); }",
        "class C { constructor() { super(); } }",
        "class C extends B { constructor() { function f(x = super()) {} } }",
        "class C extends B { constructor() { ({ m() { super(); } }); } }",
        "class C extends B { constructor() { (class { m() { super(); } }); } }",
        "class C extends B { m(x = super()) {} }",
        "class C extends B { constructor() { new super(); } }",
        "class C extends !B {}",
        "class C extends B + A {}",
    ] {
        assert!(
            compile_script_for_profile(source, ScriptProfile::DerivedClasses).is_err(),
            "{source}"
        );
    }
}
