use pigiron::{
    compiler::{compile_script_for_profile, CompileError, ForInError, Op, ScriptProfile},
    program_wire::{compile_artifact_for_profile, install_for_profile, load_artifact},
    store::{MemoryStore, NextHead, Publication, Store, StoreGroup, COALESCING_FORMAT},
    vm::{create_coalescing_compartment, run_delivery, DeliveryProgress, Endowment},
};

const PROFILE: ScriptProfile = ScriptProfile::Coalescing;

#[test]
fn lowers_left_associative_chains_with_one_result_on_each_edge() {
    let program = compile_script_for_profile("null ?? false ?? 3", PROFILE).unwrap();
    let ops = program.ops();
    let start = ops.iter().position(|op| op == &Op::Null).unwrap();
    assert_eq!(
        ops[start..start + 7],
        [
            Op::Null,
            Op::JumpIfNotNullish(start as u32 + 4),
            Op::Pop,
            Op::Bool(false),
            Op::JumpIfNotNullish(start as u32 + 7),
            Op::Pop,
            Op::Number(3.0),
        ],
    );
}

#[test]
fn handles_relocated_switch_bodies_and_formal_initializers() {
    let source = "
        switch (0) {
            case 0: const result = 0 ?? 9; result; break;
        }
        function hoisted({x = null ?? 1} = {}, y = null ?? 2) {
            function local() {}
            return x ?? y;
        }
        const arrow = (x = undefined ?? 3) => x ?? 4;
    ";
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    let program = load_artifact(artifact.bytes()).unwrap();
    assert_eq!(
        program
            .ops()
            .iter()
            .chain(program.functions().iter().flat_map(|f| &f.ops))
            .filter(|op| matches!(op, Op::JumpIfNotNullish(_)))
            .count(),
        6,
    );
}

#[test]
fn rejects_unparenthesized_mixing_and_invalid_targets_in_the_parse_phase() {
    for source in [
        "a ?? b && c",
        "a ?? b || c",
        "a && b ?? c",
        "a || b ?? c",
        "a ?? b ?? c && d",
        "a || b && c ?? d",
        "(a || b) ?? c || d",
        "(a ?? b) && c ?? d",
        "a && (b ?? c) ?? d",
        "a ?? (b && c) && d",
        "a ?? b && /unsupported/",
        "a || b ?? class {}",
        "if (false) { () => a ?? b && c; }",
        "function f() { return; a || b ?? c; }",
        "function f(x = a ?? b || c) {}",
        "const f = async () => await a && b ?? c;",
        "a ?? x => x",
        "a ?? (x) => x",
        "a ?? async x => x",
        "function f() { return a ?? async (x) => x; }",
        "const f = () => a ?? () => 1;",
        "a ?? b = c",
        "(a ?? b) += c",
        "(a ?? b) ??= c",
        "(a ?? b) &&= c",
        "(a ?? b)++",
        "--(a ?? b)",
        "[(a ?? b)] = source",
        "[a ?? b] = source",
        "({ x: (a ?? b) } = source)",
        "for ((a ?? b) of source) {}",
    ] {
        assert!(
            matches!(
                compile_script_for_profile(source, PROFILE),
                Err(CompileError::CoalescingSyntax),
            ),
            "{source}",
        );
    }
    for source in [
        "yield ?? a",
        "async (x = a ?? await b) => x",
        "for (x = null ?? true ? true : 'p' in o; false;) {}",
    ] {
        assert!(
            matches!(
                compile_script_for_profile(source, PROFILE),
                Err(CompileError::Syntax
                    | CompileError::ArrowSyntax
                    | CompileError::ForInSyntax { .. }),
            ),
            "{source}",
        );
    }
    assert!(matches!(
        compile_script_for_profile("for (x = null ?? 'p' in o; false;) {}", PROFILE),
        Err(CompileError::ForInSyntax {
            rule: ForInError::InvalidAssignmentTarget,
            ..
        }),
    ));
}

#[test]
fn keeps_other_operators_gated_and_preserves_predecessor_lowering() {
    for source in [
        "a ??= b",
        "a?.b ?? c",
        "a ?? b | c",
        "a ?? b & c",
        "a ?? b ^ c",
    ] {
        assert!(
            matches!(
                compile_script_for_profile(source, PROFILE),
                Err(CompileError::Unsupported)
            ),
            "{source}",
        );
    }
    assert!(matches!(
        compile_script_for_profile("a ?? b", ScriptProfile::GuestSymbols),
        Err(CompileError::Unsupported),
    ));

    let inherited = "let f = (() => 3); f() || (0 && 1) ? ({m(){}}).m() : 0";
    let previous = compile_script_for_profile(inherited, ScriptProfile::GuestSymbols).unwrap();
    let current = compile_script_for_profile(inherited, PROFILE).unwrap();
    assert_eq!(previous.ops(), current.ops());
    for (old, new) in previous.functions().iter().zip(current.functions()) {
        assert_eq!(old.ops, new.ops);
        assert_eq!(old.name, new.name);
    }
}

#[test]
fn preserves_values_reference_semantics_and_get_value_order() {
    let source = r#"
        const s = Symbol('s'), o = { [Symbol.toPrimitive]() { throw 1; } };
        const f = function () {};
        const absent = undefined;
        let order = '', abruptOrder = '', x, caught = '';
        const probe = {
            get left() { order += 'L'; return null; },
            get right() { order += 'R'; return 5; },
            get bypass() { order += 'B'; return 0; },
            get abrupt() { abruptOrder += 'A'; throw 23; },
            m() { return this; }
        };
        const needed = probe.left ?? probe.right;
        const skipped = probe.bypass ?? missing;
        try { missing ?? probe.right; } catch (e) {
            if (e instanceof ReferenceError) caught += 'L';
        }
        try { absent ?? missing; } catch (e) {
            if (e instanceof ReferenceError) caught += 'R';
        }
        try { probe.abrupt ?? (abruptOrder += 'S'); } catch (e) {
            if (e === 23) caught += 'A';
        }
        try { null ?? probe.abrupt; } catch (e) {
            if (e === 23) caught += 'B';
        }
        const regular = (probe.m)();
        const extracted = (probe.m ?? missing)();
        const fallback = (null ?? probe.m)();
        const computed = { [absent ?? 'key']: true };
        const grouped = (() => 2 ?? absent);
        const wrap = (a = null ?? 6) => () => a ?? 7;
        const plusIn = { p: 1 };
        let groupedIn, consequentIn;
        for (groupedIn = null ?? ('p' in plusIn); false;) {}
        for (consequentIn = null ?? true ? 'p' in plusIn : false; false;) {}
        const sequenced = (x = null ?? 42, x + 1);
        emit(new Uint8Array([
            (false ?? missing) === false,
            (0 ?? missing) === 0 && 1 / (0 ?? missing) === Infinity,
            1 / (-0 ?? missing) === -Infinity,
            (NaN ?? missing) !== (NaN ?? missing),
            ('' ?? missing) === '',
            (s ?? missing) === s,
            (o ?? missing) === o,
            (f ?? missing) === f,
            (absent ?? null ?? 3) === 3,
            (true ?? 100) === true,
            (null ?? 2 + 3 * 4) === 14,
            (1 === 2 ?? missing) === false,
            (null ?? 3 < 4) === true,
            (false ?? true ? 1 : 2) === 2,
            x === 42 && sequenced === 43,
            (null ?? (true && 7)) === 7,
            ((false || null) ?? 8) === 8,
            (true && (null ?? 9)) === 9,
            ((false ?? missing) || 10) === 10,
            (null ?? (false || 11)) === 11,
            ((true && null) ?? 12) === 12,
            (false || (null ?? 13)) === 13,
            ((null ?? true) && 14) === 14,
            (null ?? ((a) => a))(15) === 15,
            (false ?? probe[true && 'm']) === false,
            (null ?? ((x) => x)(false || 16)) === 16,
            (null ?? ((x) => x || 17)(false)) === 17,
            (null ?? (true ? true && 18 : false)) === 18,
            ((null ?? true) ? true && 19 : false) === 19,
            [null, 0, undefined].map(x => x ?? 20).join(',') === '20,0,20',
            (null ?? probe[true && 'm']) === probe.m,
            needed === 5 && skipped === 0 && order === 'LRB',
            caught === 'LRAB' && abruptOrder === 'AA',
            regular === probe && extracted === absent && fallback === absent,
            computed.key && grouped() === 2 && grouped.name === 'grouped' && wrap()() === 6,
            groupedIn && consequentIn
        ]));
    "#;
    let store = MemoryStore::new();
    let mut group = store.begin(None).unwrap();
    create_coalescing_compartment(
        &mut group,
        1,
        &[Endowment {
            name: "emit".into(),
            tag: 20,
        }],
    )
    .unwrap();
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    install_for_profile(&mut group, 1, &artifact, PROFILE).unwrap();
    let progress = run_delivery(&mut group, 1, source, 1_000_000).unwrap();
    assert!(matches!(progress, DeliveryProgress::Quiescent { .. }));
    assert!(matches!(
        group.commit(
            NextHead {
                revision: "checked".into(),
                format_version: COALESCING_FORMAT.into(),
                consumer: Vec::new(),
            },
            &[],
        ),
        Publication::Committed(_)
    ));
    let head = store.snapshot().unwrap().unwrap();
    let batch = store.batch(&head, "checked").unwrap().unwrap();
    assert_eq!(batch.len(), 1, "{batch:?}");
    assert_eq!(batch[0].tag, 20);
    assert_eq!(batch[0].payload, vec![1; 36]);
}
