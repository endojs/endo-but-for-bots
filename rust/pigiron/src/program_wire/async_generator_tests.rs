use super::*;
use crate::compiler::{AsyncGeneratorMode as Mode, CompletionKind, PendingSignature};

const PROFILE: ScriptProfile = ScriptProfile::AsyncGenerators;

#[test]
fn admits_each_callable_role_and_selects_its_own_grammar() {
    for source in [
        "async function* await() { return await 1; }",
        "async function* g() { yield; yield\n(1); yield*\n[2]; }",
        "let g = async function* self(x = 1) { yield self; yield new.target; }",
        "let g = async function* ({ x = 1 }, ...tail) { yield await x; }",
        "({ async *[1]() { yield super.x; }, async *await() { yield; } });",
        "class C extends Object { async * m(a = super.x) { yield super.x; } static async *[1]() {} }",
        "class C { static async *#p() { yield; } async *#q() { yield* C.#p(); } }",
        "async function* g(a = function await(){}) {
            function ordinary() { let await = 1; return await; }
            function* sync() { yield 1; }
            async function later() { await 1; }
            class C { x = await; static { async function* g() {} } }
            return (yield 1) + await 2;
        }",
        "function* g() { yield { async *[yield 'x']() { yield await 1; } }; }",
        "async function* g() { for await (const x of []) { yield await x; } }",
    ] {
        let artifact = compile_artifact_for_profile(source, PROFILE)
            .unwrap_or_else(|error| panic!("{source}: {error:?}"));
        load_artifact(artifact.bytes()).unwrap();
    }

    for source in [
        "(async function* await() {})",
        "(async function* eval() {})",
        "async function* yield() {}",
        "async function* g(await) {}",
        "async function* g(yield) {}",
        "async function* g(a = await 1) {}",
        "async function* g({ [yield 1]: x }) {}",
        "async function* g(a, a) {}",
        "async function* g(a) { let a; }",
        "async function* g({ a }) { 'use strict'; }",
        "async function* g() { return; void await; }",
        "async function* g() { return; yield\n* 1; }",
        "async function* g() { function nested() { yield 1; } }",
        "async function* g() { await function f() { await 1; }; }",
        "async function* g() { class C { x = await 1; } }",
        "async function* g() { super.x; }",
        "({ async *m() { super(); } });",
        "({ async\n*m() {} });",
        "class C { async *constructor() {} }",
        "class C { static async *prototype() {} }",
        "if (false) async function* g() {}",
    ] {
        assert!(
            matches!(
                compile_artifact_for_profile(source, PROFILE),
                Err(ProgramError::Compile(_))
            ),
            "{source}"
        );
    }
}

#[test]
fn pins_function_flags_and_opcode_bytes() {
    for (source, expected_flags) in [
        ("async function* g() {}", [0x01, 0x04]),
        ("(async function* g() {});", [0x03, 0x04]),
        ("({ async *m() {} });", [0x41, 0x04]),
        ("class C { async *m() {} }", [0x41, 0x24]),
        ("class C { static async *#m() {} }", [0x41, 0x24]),
    ] {
        let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
        let bytes = artifact.bytes();
        assert_eq!(&bytes[8..20], &[2, 0, 41, 0, 1, 0, 0, 0, 0, 0, 0, 0]);
        let mut artifact_reader = Reader(&bytes[56..]);
        artifact_reader.section().unwrap();
        let mut functions = artifact_reader.section().unwrap();
        let function_count = functions.u32().unwrap();
        for entry in 0..function_count {
            functions.u32().unwrap();
            let len = functions.u32().unwrap() as usize;
            functions.take(10).unwrap();
            let flags = functions.take(2).unwrap();
            if entry == function_count - 1 {
                assert_eq!(flags, expected_flags, "{source}");
            }
            protection::WireProtection::read(&mut functions, len).unwrap();
        }
        functions.end().unwrap();
    }

    let ops = [
        Op::AsyncGeneratorStart,
        Op::AsyncGeneratorYield,
        Op::AsyncGeneratorDelegate,
        Op::AsyncGeneratorReturn,
    ];
    let bytes = [0x88, 0x89, 0x8a, 0x8b];
    assert_eq!(
        encode_code(&ops, &BTreeMap::new(), PROFILE).unwrap().0,
        bytes
    );
    assert_eq!(decode_code(&bytes, &[], &mut 0, PROFILE).unwrap().0, ops);
    assert!(encode_code(&ops, &BTreeMap::new(), ScriptProfile::AsyncIteration).is_err());
    assert!(decode_code(&bytes, &[], &mut 0, ScriptProfile::AsyncIteration).is_err());
}

#[test]
fn verifies_mode_origin_and_preserves_post_pop_layout_and_abrupt_paths() {
    let source = "async function* g() {
        for await (const x of []) {
            try { return 1 + (yield x); }
            finally { yield* []; await 2; }
        }
    }";
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    let program = load_artifact(artifact.bytes()).unwrap();
    let entry = &program.functions()[0];
    let at = |op: &Op| {
        entry
            .ops
            .iter()
            .position(|candidate| candidate == op)
            .unwrap()
    };
    let start = at(&Op::AsyncGeneratorStart);
    let plain = at(&Op::AsyncGeneratorYield);
    let delegated = at(&Op::AsyncGeneratorDelegate);
    let returned = at(&Op::AsyncGeneratorReturn);
    let awaited = at(&Op::Await);
    let step = at(&Op::ForAwaitStep);
    let origins = [
        start, plain, plain, plain, delegated, delegated, delegated, delegated, delegated,
        delegated, delegated, returned, awaited, step,
    ];
    for (byte, &origin) in origins.iter().enumerate() {
        let mode = Mode::try_from(byte as u8).unwrap();
        let site = program.async_generator_site(1, origin, mode).unwrap();
        assert_eq!(site.op_index, origin);
        assert_eq!(
            program.async_generator_site_at_offset(1, site.byte_offset, mode),
            Some(site)
        );
        assert!(program.generator_site(1, origin).is_none());
        assert!(program.async_generator_site(0, origin, mode).is_none());
        for &other in &origins {
            if other != origin {
                assert!(program.async_generator_site(1, other, mode).is_none());
            }
        }
    }
    assert_eq!(Mode::try_from(0x0e), Ok(Mode::LoopClose));
    assert_eq!(Mode::try_from(0x0f), Err(()));
    let plain = program
        .async_generator_site(1, plain, Mode::PlainValue)
        .unwrap();
    assert_eq!(plain.operand_count, 1);
    let delegated = program
        .async_generator_site(1, delegated, Mode::DelegatedRequest)
        .unwrap();
    for kind in [CompletionKind::Return, CompletionKind::Throw] {
        assert!(delegated.allows_pending(&[PendingSignature {
            region: 0,
            kind,
            target: None,
        }]));
    }
}

#[test]
fn rejects_incompatible_callable_flags_and_forged_return_definitions() {
    let artifact = compile_artifact_for_profile(
        "async function* g() { if (false) return; yield null; return 1; }",
        PROFILE,
    )
    .unwrap();
    let bytes = artifact.bytes();
    let mut reader = Reader(&bytes[56..]);
    reader.section().unwrap();
    let mut entries = reader.section().unwrap();
    let entries_end = bytes.len() - reader.0.len();
    assert_eq!(entries.u32().unwrap(), 2);
    entries.u32().unwrap();
    let script_len = entries.u32().unwrap() as usize;
    entries.take(12).unwrap();
    protection::WireProtection::read(&mut entries, script_len).unwrap();
    assert_eq!(entries.u32().unwrap(), script_len as u32);
    entries.u32().unwrap();
    entries.take(10).unwrap();
    let flags_offset = entries_end - entries.0.len();
    assert_eq!(entries.u16().unwrap(), ASYNC_FLAG | GENERATOR_FLAG);
    reader.section().unwrap();
    let code = reader.section().unwrap().0;
    let base = bytes.len() - code.len() + script_len;
    let program = load_artifact(bytes).unwrap();
    let yield_pc = program.functions()[0]
        .ops
        .iter()
        .position(|op| *op == Op::AsyncGeneratorYield)
        .unwrap();
    let start = program
        .async_generator_site(1, 1, Mode::Entry)
        .unwrap()
        .byte_offset as usize;
    let yielded = program
        .async_generator_site(1, yield_pc, Mode::PlainRequest)
        .unwrap()
        .byte_offset as usize;
    let bare = bytes[base..base + yielded]
        .iter()
        .position(|byte| *byte == 0x31)
        .unwrap();
    let branch = bytes[base..base + bare]
        .iter()
        .position(|byte| *byte == 0x27)
        .unwrap();
    let mut invalid = bytes.to_vec();

    for forged in [
        ARROW_FLAG,
        METHOD_FLAG | SELF_FLAG,
        INHERITS_HOME_FLAG,
        METHOD_FLAG | (1 << ACCESSOR_SHIFT),
        EXPLICIT_CONSTRUCTOR_FLAG,
        DERIVED_RECEIVER_FLAG,
        CLASS_MEMBER_FLAG,
    ] {
        invalid[flags_offset..flags_offset + 2]
            .copy_from_slice(&(ASYNC_FLAG | GENERATOR_FLAG | forged).to_le_bytes());
        assert_eq!(load_artifact(&invalid), Err(WireError::Format));
    }
    invalid.copy_from_slice(bytes);
    invalid[8..20].copy_from_slice(&ASYNC_ITERATION_HEADER);
    assert_eq!(load_artifact(&invalid), Err(WireError::Format));
    for (offset, opcode) in [
        (start, 0x89),    // Missing start marker.
        (yielded, 0x88),  // Second marker.
        (yielded, 0x6c),  // Synchronous yield in an async generator.
        (bare - 1, 0x11), // A forged bare return attempts to fulfill with null.
    ] {
        invalid.copy_from_slice(bytes);
        invalid[base + offset] = opcode;
        assert_eq!(load_artifact(&invalid), Err(WireError::ControlFlow));
    }
    invalid.copy_from_slice(bytes);
    invalid[base + branch + 1..base + branch + 5].copy_from_slice(&(bare as u32).to_le_bytes());
    assert_eq!(load_artifact(&invalid), Err(WireError::ControlFlow));
}

#[test]
fn proves_close_from_each_abrupt_async_generator_consumer() {
    let source = "async function* g() {
        for await (const x of []) {
            yield x;
            yield* [x];
            return x;
        }
    }";
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    let program = load_artifact(artifact.bytes()).unwrap();
    let entry = &program.functions()[0];
    let acquire = entry
        .ops
        .iter()
        .position(|op| matches!(op, Op::ForAwaitAcquire(_)))
        .unwrap();
    let step = program
        .async_generator_site(1, acquire + 1, Mode::LoopStep)
        .unwrap();
    let acquire_offset = step.active_loops[0].byte_offset;
    for (op, mode) in [
        (Op::AsyncGeneratorYield, Mode::PlainReturn),
        (Op::AsyncGeneratorDelegate, Mode::DelegatedAbsentReturn),
        (Op::AsyncGeneratorReturn, Mode::BodyReturn),
    ] {
        let pc = entry
            .ops
            .iter()
            .position(|candidate| candidate == &op)
            .unwrap();
        let site = program.async_generator_site(1, pc, mode).unwrap();
        assert_eq!(site.active_loops.len(), 1);
        assert_eq!(site.operand_count, 0);
        for kind in [CompletionKind::Return, CompletionKind::Throw] {
            let close = program
                .for_await_close_site(1, pc, acquire, kind, None)
                .unwrap();
            assert!(close.requires_empty_completion);
            assert!(close.active_loops.is_empty());
            assert_eq!(
                program.for_await_close_site_at_offset(
                    1,
                    site.byte_offset,
                    acquire_offset,
                    kind,
                    None
                ),
                Some(close),
            );
            assert!(program
                .for_await_close_site_at_offset(1, site.byte_offset, acquire_offset + 1, kind, None)
                .is_none());
        }
    }
}

#[test]
fn rejects_dead_async_generator_opcodes_outside_generator_body() {
    let artifact = compile_artifact_for_profile("function f() { return; null; }", PROFILE).unwrap();
    let bytes = artifact.bytes();
    // The dead expression still occupies a one-byte Null instruction followed
    // by its SetCompletion and the synthetic fallthrough return.
    assert!(bytes.ends_with(&[0x31, 0x11, 0x2e, 0x10, 0x31]));
    for opcode in [0x88, 0x89, 0x8a, 0x8b] {
        let mut invalid = bytes.to_vec();
        let dead = invalid.len() - 4;
        invalid[dead] = opcode;
        assert_eq!(load_artifact(&invalid), Err(WireError::ControlFlow));
    }
}
