use super::*;
use crate::compiler::{CompletionKind, LoopKind, PendingSignature};

const PROFILE: ScriptProfile = ScriptProfile::AsyncIteration;

fn fixture_offsets(source: &str) -> (Vec<u8>, usize, usize, Vec<u32>, Vec<Op>) {
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    let bytes = artifact.bytes().to_vec();
    let mut reader = Reader(&bytes[56..]);
    let mut constants = reader.section().unwrap();
    let table: Vec<_> = (0..constants.u32().unwrap())
        .map(|_| {
            let start = constants.0;
            match constants.byte().unwrap() {
                1 => {
                    constants.take(8).unwrap();
                }
                2 => {
                    let units = constants.u32().unwrap() as usize;
                    constants.take(units * 2).unwrap();
                }
                _ => unreachable!(),
            }
            &start[..start.len() - constants.0.len()]
        })
        .collect();
    let mut functions = reader.section().unwrap();
    let functions_end = bytes.len() - reader.0.len();
    assert_eq!(functions.u32().unwrap(), 2);
    assert_eq!(functions.u32().unwrap(), 0);
    let script_len = functions.u32().unwrap() as usize;
    functions.take(12).unwrap();
    protection::WireProtection::read(&mut functions, script_len).unwrap();
    assert_eq!(functions.u32().unwrap(), script_len as u32);
    let function_len = functions.u32().unwrap() as usize;
    functions.take(10).unwrap();
    let flags_offset = functions_end - functions.0.len();

    reader.section().unwrap();
    let code = reader.section().unwrap().0;
    let start = bytes.len() - code.len() + script_len;
    let (ops, offsets) = decode_code(
        &code[script_len..][..function_len],
        &table,
        &mut MAX_BYTES.clone(),
        PROFILE,
    )
    .unwrap();
    (bytes, start, flags_offset, offsets, ops)
}

// Lift the three loop opcodes in an ordinary for-of artifact. This exercises
// opcode admission and proof construction independently of source lowering.
fn fixture(source: &str) -> (Vec<u8>, usize, usize, Vec<u32>) {
    let (mut bytes, start, flags_offset, offsets, ops) = fixture_offsets(source);
    let mut changed = false;
    for (op, &offset) in ops.iter().zip(&offsets) {
        let tag = match op {
            Op::ForOfAcquire(_) => 0x85,
            Op::ForOfStep => 0x86,
            Op::ForOfRepeat => 0x87,
            _ => continue,
        };
        bytes[start + offset as usize] = tag;
        changed = true;
    }
    assert!(changed);
    (bytes, start, flags_offset, offsets)
}

#[test]
fn wire_reserves_the_exact_async_loop_encodings() {
    for (op, bytes) in [
        (Op::ForAwaitAcquire(1), vec![0x85, 5, 0, 0, 0]),
        (Op::ForAwaitStep, vec![0x86]),
        (Op::ForAwaitRepeat, vec![0x87]),
    ] {
        let ops = [op, Op::Nop];
        let mut expected = bytes;
        expected.push(0x3d);
        assert_eq!(
            encode_code(&ops, &BTreeMap::new(), PROFILE).unwrap().0,
            expected
        );
        assert_eq!(decode_code(&expected, &[], &mut 0, PROFILE).unwrap().0, ops);
        for earlier in [
            ScriptProfile::OptionalChainsAndLogicalAssignment,
            ScriptProfile::Core,
        ] {
            assert!(encode_code(&ops, &BTreeMap::new(), earlier).is_err());
            assert!(decode_code(&expected, &[], &mut 0, earlier).is_err());
        }
    }
}

#[test]
fn wire_rejects_async_loop_marker_corruption_and_synchronous_dead_code() {
    let (bytes, start, flags, offsets) =
        fixture("async function f() { return 0; for (let x of []) {} }");
    assert_eq!(&bytes[8..20], &[2, 0, 40, 0, 1, 0, 0, 0, 0, 0, 0, 0]);
    assert!(matches!(
        decode_artifact(
            &bytes,
            Some(ScriptProfile::OptionalChainsAndLogicalAssignment)
        ),
        Err(WireError::Incompatible)
    ));
    let program = load_artifact(&bytes).unwrap();
    let ops = &program.functions()[0].ops;
    let step = ops.iter().position(|op| *op == Op::ForAwaitStep).unwrap();
    let repeat = ops.iter().position(|op| *op == Op::ForAwaitRepeat).unwrap();
    assert!(program.for_await_step_site(1, step).is_none());

    let mut invalid = bytes.clone();
    invalid[flags] &= !ASYNC_FLAG as u8;
    assert!(matches!(
        load_artifact(&invalid),
        Err(WireError::ControlFlow)
    ));

    for pc in [step, repeat] {
        let mut invalid = bytes.clone();
        invalid[start + offsets[pc] as usize] = 0x3d;
        assert!(matches!(
            load_artifact(&invalid),
            Err(WireError::ControlFlow)
        ));
    }

    let (mut invalid, start, _, offsets) =
        fixture("async function f() { for (let x of []) { if (x) x; } }");
    let program = load_artifact(&invalid).unwrap();
    let ops = &program.functions()[0].ops;
    let branch = ops
        .iter()
        .position(|op| matches!(op, Op::JumpIfFalse(_)))
        .unwrap();
    let step = ops.iter().position(|op| *op == Op::ForAwaitStep).unwrap();
    let target = start + offsets[branch] as usize + 1;
    invalid[target..target + 4].copy_from_slice(&offsets[step].to_le_bytes());
    assert!(matches!(
        load_artifact(&invalid),
        Err(WireError::ControlFlow)
    ));
}

#[test]
fn step_await_and_close_select_exact_layouts_and_origin() {
    use CompletionKind::{Continue, Return, Throw};

    let source = "async function f() {
        for (let x of []) {
            for (let y of []) {
                if (x) continue;
                ~y;
                let [z = await y] = [];
                try { return z; } finally { await x; }
            }
        }
    }";
    let (bytes, _, _, offsets) = fixture(source);
    let program = load_artifact(&bytes).unwrap();
    let ops = &program.functions()[0].ops;
    let inner = ops
        .iter()
        .rposition(|op| matches!(op, Op::ForAwaitAcquire(_)))
        .unwrap();
    let outer = ops
        .iter()
        .position(|op| matches!(op, Op::ForAwaitAcquire(_)))
        .unwrap();
    let step_pc = inner + 1;
    let step = program.for_await_step_site(1, step_pc).unwrap();
    assert_eq!(step.active_loops.len(), 2);
    assert_eq!(step.active_loops[1].kind, LoopKind::ForAwait);
    assert_eq!(step.saved_completion_count, 2);
    assert!(step.active_patterns.is_empty());
    assert_eq!(
        program.for_await_step_site_at_offset(1, offsets[step_pc]),
        Some(step)
    );
    assert!(program.await_site_at_offset(1, offsets[step_pc]).is_none());

    let awaited = ops.iter().position(|op| *op == Op::Await).unwrap();
    let body = program.await_site(1, awaited).unwrap();
    assert_eq!(body.active_loops.len(), 2);
    assert_eq!(body.saved_completion_count, 4);
    assert_eq!(body.active_patterns.len(), 1);
    assert!(program
        .for_await_step_site_at_offset(1, offsets[awaited])
        .is_none());

    let cont = ops
        .iter()
        .position(|op| matches!(op, Op::Continue(_)))
        .unwrap();
    let Op::Continue(target) = ops[cont] else {
        unreachable!()
    };
    assert!(program
        .for_await_close_site(1, cont, inner, Continue, Some(target as usize))
        .is_none());
    assert!(program
        .for_await_close_site(1, step_pc, inner, Throw, None)
        .is_none());
    let step_throw = program
        .for_await_close_site(1, step_pc, outer, Throw, None)
        .unwrap();
    assert!(step_throw.active_loops.is_empty());

    let coercion = ops
        .iter()
        .position(|op| *op == Op::Unary(crate::compiler::Unary::BitNot))
        .unwrap();
    assert!(program
        .for_await_close_site(1, coercion, inner, Throw, None)
        .is_some());

    let end = ops
        .iter()
        .rposition(|op| matches!(op, Op::EndPhase(_)))
        .unwrap();
    let close = program
        .for_await_close_site(1, end, inner, Return, None)
        .unwrap();
    assert_eq!(close.op_index, end);
    assert_eq!(close.byte_offset, offsets[end]);
    assert!(close.requires_empty_completion);
    assert_eq!(close.saved_completion_count, 2);
    assert_eq!(close.active_loops.len(), 1);
    assert_eq!(close.active_loops[0].acquire, outer);
    assert!(close.active_regions.is_empty());
    assert!(close.active_patterns.is_empty());
    assert!(close.allows_pending(&[]));
    assert!(!close.allows_pending(&[PendingSignature {
        region: 0,
        kind: Return,
        target: None,
    }]));
    assert_eq!(
        program.for_await_close_site_at_offset(1, offsets[end], offsets[inner], Return, None),
        Some(close)
    );
    assert!(program
        .for_await_close_site(1, end, outer, Return, None)
        .is_some());
    assert!(program
        .for_await_close_site(1, end, outer, Throw, None)
        .is_some());
}

#[test]
fn frontend_selects_async_roles_and_strict_head_grammar() {
    for source in [
        "async function f() { for\nawait (var x of []) {} }",
        "async function f() { let async; for await (async of []) {} }",
        "const f = async () => { for await (let [x, ...[y]] of await work) {} };",
        "const f = async function () { for await (const {x: y = await work} of []) {} };",
        "({ async f() { for await (super[await work] of []) {} } });",
        "class C { #p; async f() { for await (this.#p of []) {} } }",
        "class C { static async #f() { for await (let x of []) {} } }",
        "class C { static async f() { for await (let x of []) {} } }",
        "async function f() { a: b: for await (let x of (left, right)) { if (x) continue a; continue b; } }",
        "async function f() { let x; for await ([x, ...[x]] of []) {} }",
        "async function f() { for await ([object[await key] = await fallback] of []) {} }",
        "async function f() { for await ({[await key]: object[await member] = await fallback, ...object.rest} of []) {} }",
        "({ async f() { for await ({x: super[await key] = await fallback, ...super.rest} of []) {} } });",
        "class D extends B { constructor() { const f = async () => { for await ({p: super.x} of []) {} }; super(); } }",
        "class D extends B { constructor() { const f = async () => { return 0; for await ({p: super.x} of []) {} }; super(); } }",
    ] {
        compile_artifact_for_profile(source, PROFILE)
            .unwrap_or_else(|error| panic!("{source}: {error:?}"));
    }

    for source in [
        "for await (let x of []) {}",
        "async function f() { function g() { for await (let x of []) {} } }",
        "function f() { return 1; for await (let x of []) {} }",
        "class C { static { for await (let x of []) {} } }",
        r"async function f() { for aw\u0061it (let x of []) {} }",
        r"async function f() { for await (let x \u006ff []) {} }",
        "async function f() { for await (let x of a, b) {} }",
        "async function f() { for await (let x in y) {} }",
        "async function f() { for await (var x = a of y) {} }",
        "async function f() { for await (const x, y of []) {} }",
        "async function f() { for await (let [x, x] of []) {} }",
        "async function f() { for await (let {x} of []) { var x; } }",
        "async function f() { for await (eval of []) {} }",
        "async function f() { for await (let arguments of []) {} }",
        "async function f() { for await (object?.p of []) {} }",
        "async function f() { for await ([7] of []) {} }",
    ] {
        assert!(
            matches!(
                compile_artifact_for_profile(source, PROFILE),
                Err(ProgramError::Compile(CompileError::AsyncIterationSyntax))
            ),
            "{source}"
        );
    }

    assert!(matches!(
        compile_artifact_for_profile(
            "async function f() { for await (let x of []) {} }",
            ScriptProfile::OptionalChainsAndLogicalAssignment
        ),
        Err(ProgramError::Compile(CompileError::Unsupported))
    ));
}

#[test]
fn held_pattern_reference_immediates_are_canonical() {
    use crate::compiler::PatternAssignmentReference::{Private, Public, Super};
    for (op, bytes) in [
        (
            Op::PatternGetWithReference(1, true, Private),
            vec![0x4c, 1, 0, 0, 0x40, 1],
        ),
        (
            Op::PatternObjectRestWithReference(3, Public),
            vec![0x4d, 3, 0, 0, 0x80],
        ),
        (
            Op::PatternGetWithReference(1023, false, Super),
            vec![0x4c, 255, 3, 0, 0xc0, 0],
        ),
    ] {
        assert_eq!(
            encode_code(std::slice::from_ref(&op), &BTreeMap::new(), PROFILE)
                .unwrap()
                .0,
            bytes
        );
        assert_eq!(decode_code(&bytes, &[], &mut 0, PROFILE).unwrap().0, [op]);
        let mut invalid = bytes;
        invalid[2] |= 4;
        assert!(matches!(
            decode_code(&invalid, &[], &mut 0, PROFILE),
            Err(WireError::ControlFlow)
        ));
    }
}

#[test]
fn wire_rejects_forged_pattern_reference_role_and_loop_ownership() {
    let (bytes, start, _, offsets, ops) =
        fixture_offsets("async function f() { for await ({key: object.name} of []) {} }");
    let site = ops
        .iter()
        .position(|op| matches!(op, Op::PatternGetWithReference(..)))
        .unwrap();
    let index = start + offsets[site] as usize + 4;
    assert_eq!(bytes[index], 0x80);
    for role in [0x00, 0x40, 0xc0] {
        let mut invalid = bytes.clone();
        invalid[index] = role;
        assert!(matches!(
            load_artifact(&invalid),
            Err(WireError::ControlFlow)
        ));
    }

    let mut invalid = bytes;
    for (&offset, op) in offsets.iter().zip(ops) {
        invalid[start + offset as usize] = match op {
            Op::ForAwaitAcquire(_) => 0x41,
            Op::ForAwaitStep => 0x42,
            Op::ForAwaitRepeat => 0x43,
            _ => continue,
        };
    }
    assert!(matches!(
        load_artifact(&invalid),
        Err(WireError::ControlFlow)
    ));
}

#[test]
fn close_proof_retains_the_pending_relation_of_an_enclosing_finally() {
    use CompletionKind::{Break, Continue, Normal, Return, Throw};

    let source = "async function f() {
        try { if (gate) return 1; throw 2; }
        finally { for await (const value of []) { break; } }
    }";
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    let program = load_artifact(artifact.bytes()).unwrap();
    let ops = &program.functions()[0].ops;
    let acquire = ops
        .iter()
        .position(|op| matches!(op, Op::ForAwaitAcquire(_)))
        .unwrap();
    let (origin, target) = ops
        .iter()
        .enumerate()
        .find_map(|(pc, op)| match op {
            Op::Break(target) => Some((pc, *target as usize)),
            _ => None,
        })
        .unwrap();
    let close = program
        .for_await_close_site(1, origin, acquire, Break, Some(target))
        .unwrap();
    assert!(close.active_loops.is_empty());
    assert_eq!(close.active_regions.len(), 1);
    assert_eq!(close.saved_completion_count, 1);
    assert!(!close.allows_pending(&[]));
    for (kind, allowed) in [(Return, true), (Throw, true), (Normal, false)] {
        assert_eq!(
            close.allows_pending(&[PendingSignature {
                region: 0,
                kind,
                target: None
            }]),
            allowed
        );
    }
    for (kind, target) in [
        (Break, None),
        (Break, Some(target + 1)),
        (Continue, Some(target)),
        (Throw, None),
    ] {
        assert!(program
            .for_await_close_site(1, origin, acquire, kind, target)
            .is_none());
    }
}
