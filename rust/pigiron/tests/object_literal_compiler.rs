use pigiron::{
    compiler::{compile_script_for_profile, CompileError, Op, ScriptProfile},
    program_wire::{compile_artifact_for_profile, load_artifact},
};

const PROFILE: ScriptProfile = ScriptProfile::ObjectRestSpread;

#[test]
fn matches_literal_intervals_and_keeps_definition_order() {
    let artifact = compile_artifact_for_profile(
        "let r = { __proto__: p, first: first(), ...{ ...nested }, first: again() };",
        PROFILE,
    )
    .unwrap();
    let program = load_artifact(artifact.bytes()).unwrap();
    let ops = program.ops();
    let begins: Vec<_> = ops
        .iter()
        .enumerate()
        .filter_map(|(pc, op)| match op {
            Op::ObjectLiteralBegin(end) => Some((pc, *end as usize)),
            _ => None,
        })
        .collect();
    let [(outer, outer_end), (inner, inner_end)] = begins.as_slice() else {
        panic!("expected two literal intervals")
    };
    assert!(outer < inner && inner < inner_end && inner_end < outer_end);
    assert_eq!(ops[outer + 1], Op::Load("p".into()));
    assert_eq!(ops[outer + 2], Op::ObjectLiteralSetPrototype);
    assert!(
        matches!(&ops[inner - 1], Op::ObjectLiteralDefine(key) if key.iter().copied().eq("first".encode_utf16()))
    );
    assert_eq!(ops[inner + 1], Op::Load("nested".into()));
    assert_eq!(ops[inner + 2], Op::ObjectLiteralSpread);
    assert_eq!(ops[*inner_end], Op::ObjectLiteralEnd);
    assert_eq!(ops[inner_end + 1], Op::ObjectLiteralSpread);
    assert!(
        matches!(&ops[outer_end - 1], Op::ObjectLiteralDefine(key) if key.iter().copied().eq("first".encode_utf16()))
    );
    assert_eq!(ops[*outer_end], Op::ObjectLiteralEnd);
}

#[test]
fn duplicate_proto_setter_range_does_not_apply_to_cover_patterns() {
    let source =
        r#"/* é */ function f() { return; ({ __proto__: p, ...other, '\u005f_proto__': q }); }"#;
    let quoted_key = r#"'\u005f_proto__'"#;
    let start = source.find(quoted_key).unwrap();
    assert!(matches!(
        compile_script_for_profile(source, PROFILE),
        Err(CompileError::DuplicateProtoSetter { start: at, end })
            if at == start && end == start + quoted_key.len()
    ));

    for source in [
        "({__proto__: a, '__proto__': b} = source);",
        "({ outer: { __proto__: a, __proto__: b }, ...target.rest } = source);",
        "([{__proto__: a, __proto__: b}] = source);",
        "for ({__proto__: a, __proto__: b} of source) {}",
        "for ({__proto__: a, __proto__: b} in source) {}",
    ] {
        assert!(
            matches!(
                compile_script_for_profile(source, PROFILE),
                Err(CompileError::Unsupported)
            ),
            "{source}"
        );
    }

    let source = "let {__proto__: a, '__proto__': b, ...rest} = source;";
    assert!(compile_script_for_profile(source, PROFILE).is_ok());
}

#[test]
fn full_source_checks_malformed_spread_and_binding_rest() {
    for source in [
        "function f() { return; ({...}); }",
        "function f() { return; ({...input,,}); }",
        "function f() { return; ({......input}); }",
    ] {
        assert!(
            matches!(
                compile_script_for_profile(source, PROFILE),
                Err(CompileError::Syntax)
            ),
            "{source}"
        );
    }
    for source in [
        "let {...rest,} = source;",
        "function f({...rest = 0}) {}",
        "const f = ({...obj.x}) => 0;",
        "function f() { return; let {...obj[x]} = source; }",
        "for (let {...{r}} in source) {}",
        "try {} catch ({...r,}) {}",
    ] {
        assert!(
            matches!(
                compile_script_for_profile(source, PROFILE),
                Err(CompileError::BindingSyntax)
            ),
            "{source}"
        );
    }
}

#[test]
fn preserves_inherited_plain_literals_and_names_only_data_definitions() {
    let old_profile = ScriptProfile::IterableSpread;
    let plain = "let r = { __proto__, method: function () {}, empty: {} };";
    let old = compile_script_for_profile(plain, old_profile).unwrap();
    let new = compile_script_for_profile(plain, PROFILE).unwrap();
    assert_eq!(old.ops(), new.ops());
    assert_eq!(old.functions(), new.functions());
    for new_surface in ["({...obj});", "({ __proto__: null });"] {
        assert!(matches!(
            compile_script_for_profile(new_surface, old_profile),
            Err(CompileError::Unsupported)
        ));
    }

    let program = compile_script_for_profile(
        "({__proto__: (function () {}), __proto__, ...{...null}, named: (() => 0),});",
        PROFILE,
    )
    .unwrap();
    assert!(program.functions()[0].name.is_empty());
    assert_eq!(
        program.functions()[1].name,
        "named".encode_utf16().collect::<Vec<_>>()
    );
    assert!(program.ops().contains(&Op::ObjectLiteralDefine(
        "__proto__".encode_utf16().collect()
    )));
}

#[test]
fn await_remains_an_ordinary_operand_producer_inside_a_literal() {
    let artifact = compile_artifact_for_profile(
        "async function f() {
             return { __proto__: await proto(), ...await source(), x: await value() };
         }",
        PROFILE,
    )
    .unwrap();
    let program = load_artifact(artifact.bytes()).unwrap();
    let ops = &program.functions()[0].ops;
    let successors: Vec<_> = ops
        .windows(2)
        .filter(|pair| pair[0] == Op::Await)
        .map(|pair| &pair[1])
        .collect();
    assert_eq!(
        successors,
        [
            &Op::ObjectLiteralSetPrototype,
            &Op::ObjectLiteralSpread,
            &Op::ObjectLiteralDefine(vec![u16::from(b'x')]),
        ]
    );
}

#[test]
fn literal_end_and_nested_spread_relocate_with_switch_clauses() {
    let artifact = compile_artifact_for_profile(
        "switch (test) {
             case 1: function f() {}
             case 2: call(...[{...test ? left : right}]); break;
             default: ({__proto__: proto});
         }",
        PROFILE,
    )
    .unwrap();
    let program = load_artifact(artifact.bytes()).unwrap();
    let ops = program.ops();
    let ranges: Vec<_> = ops
        .iter()
        .enumerate()
        .filter_map(|(begin, op)| match op {
            Op::ObjectLiteralBegin(end) => Some((begin, *end as usize, Op::ObjectLiteralEnd)),
            Op::SpreadBegin(_, end) => Some((begin, *end as usize, Op::SpreadEnd)),
            _ => None,
        })
        .collect();
    assert_eq!(ranges.len(), 3);
    for (begin, end, closing) in ranges {
        assert!(begin < end);
        assert_eq!(ops[end], closing);
    }
}
