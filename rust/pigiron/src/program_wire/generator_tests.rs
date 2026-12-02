use super::*;
use crate::compiler::{CompletionKind, ExpressionOperandKind, PendingSignature};

const PROFILE: ScriptProfile = ScriptProfile::Generators;

#[test]
fn yield_uses_assignment_precedence_and_line_terminator_rules() {
    for source in [
        "function* g() { yield\n(1); yield*\n[2]; yield/**/3, 4; }",
        "function* g() { let x = yield 1 in {}; return 2 ** (yield x); }",
        "function* g() { for (let x = yield 1; x;) break; }",
        "function* g() { for (let x of yield []) break; }",
        "function* g() { return (yield (x => x), yield yield 2); }",
        "function* g() { return { *[yield 'key'](x = super.x) { yield super.y; } }; }",
        "function* g(a = function* () { yield 1; }) { let await = 2; yield await; }",
        "async function f() { return { *[await 'key']() { yield 1; } }; }",
        "({ *__proto__() { yield 1; }, *async() { yield 2; }, *yield() { yield 3; } });",
        "let g = function* self(a) { yield self; };",
    ] {
        compile_artifact_for_profile(source, PROFILE)
            .unwrap_or_else(|error| panic!("{source}: {error:?}"));
    }

    for source in [
        "function* g() { yield\n* 1; }",
        "function* g() { yield/*\n*/*1; }",
        "function* g() { yield*; }",
        "function* g() { yield = 1; }",
        "function* g() { return 2 + yield 1; }",
        "function* g() { return (() => yield 1); }",
        "function* g() { function f() { yield 1; } }",
        "function* g() { return ((a = yield 1) => a); }",
        "function* g(a = yield 1) {}",
        "function* g({[yield 1]: x}) {}",
        "function* g(yield) {}",
        r"function* g() { yi\u0065ld 1; }",
        "function* g() { return super.x; }",
        "({ *g() { super(); } });",
        "({ *[yield 1]() {} });",
        "async function* g() {}",
        "({ async *g() {} });",
        "if (true) function* g() {}",
    ] {
        assert!(
            matches!(
                compile_artifact_for_profile(source, PROFILE),
                Err(ProgramError::Compile(_))
            ),
            "{source}"
        );
    }

    for source in [
        "function* g() { yield 1; }",
        "let g = function* self() {};",
        "({ *g() {} });",
    ] {
        assert!(matches!(
            compile_artifact_for_profile(source, ScriptProfile::AggregateError),
            Err(ProgramError::Compile(CompileError::Unsupported))
        ));
    }
    for source in [
        "yield 1;",
        "var yield;",
        "yield: {}",
        "function f(...x = []) {}",
    ] {
        assert!(
            matches!(
                compile_artifact_for_profile(source, ScriptProfile::AggregateError),
                Err(ProgramError::Compile(CompileError::Syntax))
            ),
            "{source}"
        );
    }
}

#[test]
fn generation_sites_capture_instantiated_scope_and_pending_completion() {
    let source = "({ *g(x = 1) {
        function hoisted() {}
        try { return super.x += yield x; }
        finally { yield* [1]; }
    } });";
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    let program = load_artifact(artifact.bytes()).unwrap();
    let function = &program.functions()[0];
    assert!(function.is_generator);
    assert_eq!(function.method, Some(MethodKind::Ordinary));
    let mut sites = function
        .ops
        .iter()
        .enumerate()
        .filter_map(|(pc, op)| program.generator_site(1, pc).map(|site| (op, site)));
    let (op, start) = sites.next().unwrap();
    assert_eq!(op, &Op::GeneratorStart);
    assert!(
        matches!(&function.ops[start.op_index - 1], Op::InstantiateBody(_, hoisted, _) if hoisted[0].0 == "hoisted")
    );
    assert!(start.requires_empty_completion);
    assert_eq!(start.operand_count, 0);
    assert_eq!(start.saved_completion_count, 0);
    assert_eq!(start.scope_entries.len(), 2);
    assert!(start.active_regions.is_empty());
    assert!(start.allows_pending(&[]));

    let (op, plain) = sites.next().unwrap();
    assert_eq!(op, &Op::Yield);
    assert_eq!(
        plain.expression_operands,
        [
            (0, ExpressionOperandKind::CanonicalSuperBase),
            (1, ExpressionOperandKind::PropertyKey),
        ]
    );
    assert_eq!(plain.operand_count, 3);
    assert!(!plain.requires_empty_completion);
    assert!(program.await_site(1, plain.op_index).is_none());

    let (op, delegate) = sites.next().unwrap();
    assert_eq!(op, &Op::YieldDelegate);
    assert_eq!(
        program.generator_site_at_offset(1, delegate.byte_offset),
        Some(delegate.clone())
    );
    assert!(!delegate.allows_pending(&[]));
    for kind in [CompletionKind::Return, CompletionKind::Throw] {
        assert!(delegate.allows_pending(&[PendingSignature {
            region: 0,
            kind,
            target: None,
        }]));
    }
    assert!(!delegate.allows_pending(&[PendingSignature {
        region: 0,
        kind: CompletionKind::Normal,
        target: None,
    }]));
    assert!(sites.next().is_none());
}

#[test]
fn yield_retains_loop_head_binding_and_statement_intervals() {
    use crate::compiler::LoopKind;

    let source = "({ *g() {
        for (super[yield 'head'] of [[]]) {
            try { let [x = yield 'pattern'] = [undefined]; }
            finally { switch (0) { case yield 'case': break; } }
        }
    } });";
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    let program = load_artifact(artifact.bytes()).unwrap();
    let sites = program.functions()[0]
        .ops
        .iter()
        .enumerate()
        .filter(|(_, op)| **op == Op::Yield)
        .map(|(pc, _)| program.generator_site(1, pc).unwrap())
        .collect::<Vec<_>>();
    let [head, pattern, case] = &sites[..] else {
        panic!("expected three yields");
    };
    for site in [head, pattern, case] {
        assert_eq!(site.active_loops.len(), 1);
        assert_eq!(site.active_loops[0].kind, LoopKind::ForOf);
    }
    assert_eq!(
        head.expression_operands,
        [(0, ExpressionOperandKind::ForOfYield)]
    );
    assert_eq!(pattern.active_patterns.len(), 1);
    assert_eq!(pattern.binding_references.len(), 1);
    assert!(case.operand_count > 0);
    assert!(case.allows_pending(&[PendingSignature {
        region: 0,
        kind: CompletionKind::Return,
        target: None,
    }]));
}

#[test]
fn loader_rejects_forged_generator_flags_partitions_and_unreachable_opcodes() {
    let artifact = compile_artifact_for_profile(
        "function* g() { if (null) return 1; return yield null; }",
        PROFILE,
    )
    .unwrap();
    let bytes = artifact.bytes();
    let mut reader = Reader(&bytes[56..]);
    reader.section().unwrap();
    let entries_start = bytes.len() - reader.0.len() + 4;
    let mut entries = reader.section().unwrap();
    let entries_end = entries_start + entries.0.len();
    assert_eq!(entries.u32().unwrap(), 2);
    assert_eq!(entries.u32().unwrap(), 0);
    let script_len = entries.u32().unwrap() as usize;
    entries.take(10).unwrap();
    let entry_flags = entries_end - entries.0.len();
    assert_eq!(entries.u16().unwrap(), 0);
    protection::WireProtection::read(&mut entries, script_len).unwrap();
    assert_eq!(entries.u32().unwrap(), script_len as u32);
    let generator_len = entries.u32().unwrap() as usize;
    entries.take(10).unwrap();
    let function_flags = entries_end - entries.0.len();
    assert_eq!(entries.u16().unwrap(), GENERATOR_FLAG);
    reader.section().unwrap();
    let code = reader.section().unwrap().0;
    let function_offset = bytes.len() - code.len() + script_len;
    let program = load_artifact(bytes).unwrap();
    let ops = &program.functions()[0].ops;
    let site_offset = |op: &Op| {
        let pc = ops.iter().position(|candidate| candidate == op).unwrap();
        program.generator_site(1, pc).unwrap().byte_offset as usize
    };
    let start = site_offset(&Op::GeneratorStart);
    let plain = site_offset(&Op::Yield);
    assert_eq!(bytes[function_offset + start], 0x6b);
    assert_eq!(bytes[function_offset + plain], 0x6c);
    assert_eq!(bytes[function_offset + plain - 1], 0x11); // Null operand.
    assert_eq!(bytes[function_offset + generator_len - 1], 0x31); // ReturnFunction.

    let mut invalid = bytes.to_vec();
    for incompatible in [
        ASYNC_FLAG,
        ARROW_FLAG,
        INHERITS_HOME_FLAG,
        METHOD_FLAG | 128,
    ] {
        invalid[function_flags..function_flags + 2]
            .copy_from_slice(&(GENERATOR_FLAG | incompatible).to_le_bytes());
        assert_eq!(load_artifact(&invalid), Err(WireError::Format));
    }
    invalid.copy_from_slice(bytes);
    invalid[entry_flags..entry_flags + 2].copy_from_slice(&GENERATOR_FLAG.to_le_bytes());
    assert_eq!(load_artifact(&invalid), Err(WireError::Format));
    invalid.copy_from_slice(bytes);
    invalid[8..20].copy_from_slice(&AGGREGATE_ERROR_HEADER);
    assert_eq!(load_artifact(&invalid), Err(WireError::Format));
    invalid[function_flags..function_flags + 2].copy_from_slice(&0u16.to_le_bytes());
    assert_eq!(load_artifact(&invalid), Err(WireError::Incompatible));

    for (offset, replacement) in [
        (start, 0x6c),             // Missing start and yield in prologue.
        (plain, 0x6b),             // Second start.
        (plain - 1, 0x2d),         // ResetCompletion instead of pushing an operand.
        (generator_len - 1, 0x6d), // Unreachable yield* lacks a successor.
    ] {
        invalid.copy_from_slice(bytes);
        invalid[function_offset + offset] = replacement;
        assert_eq!(load_artifact(&invalid), Err(WireError::ControlFlow));
    }
    invalid.copy_from_slice(bytes);
    invalid[function_flags..function_flags + 2].copy_from_slice(&0u16.to_le_bytes());
    assert_eq!(load_artifact(&invalid), Err(WireError::ControlFlow));

    let branch = code[script_len..]
        .iter()
        .position(|byte| *byte == 0x27)
        .unwrap();
    invalid.copy_from_slice(bytes);
    invalid[function_offset + branch + 1..function_offset + branch + 5]
        .copy_from_slice(&(start as u32).to_le_bytes());
    assert_eq!(load_artifact(&invalid), Err(WireError::ControlFlow));
}
