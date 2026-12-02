use pigiron::{
    compiler::{compile_script_for_profile, CompileError, Op, ScriptProfile, SpreadKind},
    program_wire::{compile_artifact_for_profile, load_artifact},
};

#[test]
fn spread_lists_preserve_order_and_link_to_the_matching_end() {
    let source = "(obj[key()])(first(), ...[,...xs,,], last()); new C(...xs,);";
    let artifact = compile_artifact_for_profile(source, ScriptProfile::IterableSpread).unwrap();
    let program = load_artifact(artifact.bytes()).unwrap();
    let ops = program.ops();
    let begins: Vec<_> = ops
        .iter()
        .enumerate()
        .filter_map(|(pc, op)| {
            if let Op::SpreadBegin(kind, end) = op {
                Some((pc, *kind, *end as usize))
            } else {
                None
            }
        })
        .collect();
    let [(call, SpreadKind::Call, call_end), (array, SpreadKind::Array, array_end), (construct, SpreadKind::Construct, construct_end)] =
        begins.as_slice()
    else {
        panic!("unexpected begins: {begins:?}");
    };
    assert!(call < array && array < array_end && array_end < call_end && call_end < construct);
    assert_eq!(ops[call - 1], Op::Get);
    assert_eq!(ops[array - 1], Op::SpreadAppend);
    assert_eq!(
        &ops[array + 1..=(*array_end + 1)],
        &[
            Op::SpreadHoles(1),
            Op::Load("xs".into()),
            Op::SpreadIterate,
            Op::SpreadHoles(1),
            Op::SpreadEnd,
            Op::SpreadIterate,
        ]
    );
    assert_eq!(ops[call_end - 1], Op::SpreadAppend);
    assert_eq!(ops[*call_end], Op::SpreadEnd);
    assert_eq!(ops[construct - 1], Op::Load("C".into()));
    assert_eq!(
        &ops[construct + 1..=*construct_end],
        &[Op::Load("xs".into()), Op::SpreadIterate, Op::SpreadEnd]
    );
}

#[test]
fn lists_without_spreads_keep_the_inherited_lowering() {
    let source = "f(a,); new C(b,); [, c,,];";
    let old = compile_script_for_profile(source, ScriptProfile::BoundFunctions).unwrap();
    let new = compile_script_for_profile(source, ScriptProfile::IterableSpread).unwrap();
    assert_eq!(old.ops(), new.ops());
    assert!(new.ops().contains(&Op::Call(1)));
    assert!(new.ops().contains(&Op::Construct(1)));
    assert!(new.ops().contains(&Op::Array(3)));
}

#[test]
fn malformed_spread_lists_fail_in_dead_source() {
    let profile = ScriptProfile::IterableSpread;
    for source in [
        "function f() { return; f(...); }",
        "function f() { return; new C(...xs,,); }",
        "function f() { return; [...]; }",
        "function f() { return; f(, ...xs); }",
        "function f() { return; f(......xs); }",
    ] {
        assert!(
            matches!(
                compile_script_for_profile(source, profile),
                Err(CompileError::Syntax)
            ),
            "{source}"
        );
    }
    assert!(matches!(
        compile_script_for_profile("f(...xs);", ScriptProfile::BoundFunctions),
        Err(CompileError::Unsupported)
    ));
}

#[test]
fn spread_end_and_expression_joins_relocate_with_switch_clauses() {
    let source = "
        switch (test) {
            case 1: function f() {}
            case 2: fn(...(test ? xs : ys), ...obj[f()]);
            default: [ ...xs ];
        }
    ";
    let artifact = compile_artifact_for_profile(source, ScriptProfile::IterableSpread).unwrap();
    let program = load_artifact(artifact.bytes()).unwrap();
    let ops = program.ops();
    let count = ops
        .iter()
        .enumerate()
        .filter_map(|(index, instruction)| match instruction {
            Op::SpreadBegin(_, end) => Some((index, *end as usize)),
            _ => None,
        })
        .inspect(|(begin, end)| {
            assert!(begin < end);
            assert_eq!(ops[*end], Op::SpreadEnd);
        })
        .count();
    assert_eq!(count, 2);
}

#[test]
fn await_stays_in_the_spread_operand_and_in_uses_the_list_context() {
    let script = compile_script_for_profile(
        "
        async function f(xs) {
            fn(...xs, await first(), ...await later());
            for (var x = fn(...'x' in xs ? xs : []); false;) {}
        }
        ",
        ScriptProfile::IterableSpread,
    )
    .unwrap();
    let ops = &script.functions()[0].ops;
    let await_successors: Vec<_> = ops
        .windows(2)
        .filter(|pair| pair[0] == Op::Await)
        .map(|pair| &pair[1])
        .collect();
    assert_eq!(await_successors, [&Op::SpreadAppend, &Op::SpreadIterate]);
}
