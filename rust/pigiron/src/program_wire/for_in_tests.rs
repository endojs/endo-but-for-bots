use super::*;
use crate::compiler::{ForInError, LoopKind};

fn artifact(source: &str) -> CompiledArtifact {
    compile_artifact_for_profile(source, ScriptProfile::ForIn)
        .unwrap_or_else(|error| panic!("{source}: {error:?}"))
}

#[test]
fn for_in_heads_respect_the_in_parameter_and_inherited_loop_grammar() {
    for source in [
        "for (var key in before(), (name in object), object) {}",
        "for (let key in (key)) {}",
        "for (const {['length' in String.prototype]: key} in object) {}",
        "for (var [head, ...rest] in object) {}",
        "for (target[name in object] in object) {}",
        "for ((target[name in object]) in object) {}",
        "for (let i = (name in object); i; i = false) {}",
        "for (let x of (before(), values)) {}",
        "for (async in object) {}",
    ] {
        load_artifact(artifact(source).bytes()).unwrap();
    }

    let source = "for (var key in object) {}";
    assert!(matches!(
        compile_artifact_for_profile(source, ScriptProfile::PromiseMethods),
        Err(ProgramError::Compile(CompileError::Unsupported))
    ));
    assert!(matches!(
        compile_artifact_for_profile("for (let x of first, second) {}", ScriptProfile::ForIn),
        Err(ProgramError::Compile(CompileError::Syntax))
    ));
    for source in [
        "for ([member.prop, {x = fallback}] in object) {}",
        "for ({[name in object]: member.prop} in object) {}",
        "for ([[x].property] in object) {}",
    ] {
        assert!(matches!(
            compile_artifact_for_profile(source, ScriptProfile::ForIn),
            Err(ProgramError::Compile(CompileError::Unsupported))
        ));
    }
}

#[test]
fn for_in_proves_strict_errors_after_refining_the_head() {
    for (source, rule, offending) in [
        (
            "for (var x = 1 in obj) {}",
            ForInError::DeclarationInitializer,
            "var x = 1",
        ),
        (
            "for (let x, y in obj) {}",
            ForInError::MultipleDeclarations,
            "let x, y",
        ),
        (
            "for (const [x, x] in obj) {}",
            ForInError::DuplicateLexicalName,
            "const [x, x]",
        ),
        (
            "function f() { return; for (let x in obj) { var x; } }",
            ForInError::LexicalBodyConflict,
            "in obj) { var x; }",
        ),
        (
            r"for (\u0065val in obj) {}",
            ForInError::InvalidAssignmentTarget,
            r"\u0065val",
        ),
        (
            "for (obj?.name in obj) {}",
            ForInError::InvalidAssignmentTarget,
            "obj?.name",
        ),
        (
            "for (1 in obj) {}",
            ForInError::InvalidAssignmentTarget,
            "1",
        ),
        (
            "for ([1] in obj) {}",
            ForInError::InvalidAssignmentTarget,
            "1",
        ),
        (
            r"for (var \u0061rguments in obj) {}",
            ForInError::InvalidBinding,
            r"var \u0061rguments",
        ),
        (
            "block: { for (const x in obj) continue block; }",
            ForInError::InvalidLabelledTransfer,
            "continue block;",
        ),
        (
            "async function f() { for await (let x in obj) {} }",
            ForInError::InvalidAwait,
            "let x",
        ),
    ] {
        let Err(ProgramError::Compile(CompileError::ForInSyntax {
            rule: actual,
            start,
            end,
        })) = compile_artifact_for_profile(source, ScriptProfile::ForIn)
        else {
            panic!("missing early error proof for {source}");
        };
        assert_eq!(actual, rule, "{source}");
        assert_eq!(&source[start..end], offending, "{source}");
    }
    for source in [
        "let key; for (var key in null) {}",
        "function f() { let key; return; for (var {key} in null) {} }",
        "for (([x]) in obj) {}",
        "for ([...x, y] in obj) {}",
        "for ([1 trailing] in obj) {}",
        "for (let key in obj) label: function bad() {}",
    ] {
        assert!(
            matches!(
                compile_artifact_for_profile(source, ScriptProfile::ForIn),
                Err(ProgramError::Compile(
                    CompileError::Syntax | CompileError::ForInSyntax { .. }
                ))
            ),
            "{source}"
        );
    }
}

#[test]
fn for_in_wire_checks_interval_kind_including_dead_code() {
    let artifact = artifact("for (const key in object) { key; }");
    let program = load_artifact(artifact.bytes()).unwrap();
    assert_eq!(&artifact.bytes()[8..20], &FOR_IN_HEADER);
    let acquire = program
        .ops()
        .iter()
        .position(|op| matches!(op, Op::ForInAcquire(_)))
        .unwrap();
    let interval = program.loop_interval(0, acquire).unwrap();
    assert_eq!(interval.kind, LoopKind::ForIn);
    let mut reader = Reader(&artifact.bytes()[56..]);
    for _ in 0..3 {
        reader.section().unwrap();
    }
    let code = reader.section().unwrap().0;
    let origin = artifact.bytes().len() - code.len();
    let acquire = origin + interval.byte_offset as usize;
    assert_eq!(artifact.bytes()[acquire], 0x53);
    assert_eq!(artifact.bytes()[acquire + 5], 0x54);
    assert_eq!(
        artifact.bytes()[origin
            + u32::from_le_bytes(
                artifact.bytes()[acquire + 1..acquire + 5]
                    .try_into()
                    .unwrap()
            ) as usize
            - 1],
        0x55
    );

    let mut wrong_profile = artifact.bytes().to_vec();
    wrong_profile[8..20].copy_from_slice(&PROMISE_METHODS_HEADER);
    assert_eq!(load_artifact(&wrong_profile), Err(WireError::Incompatible));

    for (position, op) in [(acquire, 0x41), (acquire + 5, 0x42)] {
        let mut bad_kind = artifact.bytes().to_vec();
        bad_kind[position] = op;
        assert_eq!(load_artifact(&bad_kind), Err(WireError::ControlFlow));
    }

    let dead = self::artifact("function f() { return; for (const key in object) {} }");
    let mut bytes = dead.bytes().to_vec();
    let repeat = bytes.iter().rposition(|&byte| byte == 0x55).unwrap();
    bytes[repeat] = 0x43;
    assert_eq!(load_artifact(&bytes), Err(WireError::ControlFlow));
}

#[test]
fn await_sites_keep_mixed_loop_order_and_exclude_unacquired_rhs() {
    let artifact = artifact(
        "async function f(obj, values, gate) {
            outer: for (const key in obj) {
                try {
                    for (const value of values) {
                        for (obj[await gate] in await gate) {
                            continue outer;
                        }
                    }
                } finally {
                    await gate;
                }
            }
        }",
    );
    let program = load_artifact(artifact.bytes()).unwrap();
    let sites: Vec<_> = program.functions()[0]
        .ops
        .iter()
        .enumerate()
        .filter(|(_, op)| **op == Op::Await)
        .map(|(pc, _)| program.await_site(1, pc).unwrap())
        .collect();
    let kinds = |site: &crate::compiler::AwaitSite| {
        site.active_loops
            .iter()
            .map(|entry| entry.kind)
            .collect::<Vec<_>>()
    };
    assert_eq!(kinds(&sites[0]), [LoopKind::ForIn, LoopKind::ForOf]);
    assert_eq!(
        kinds(&sites[1]),
        [LoopKind::ForIn, LoopKind::ForOf, LoopKind::ForIn]
    );
    assert_eq!(kinds(&sites[2]), [LoopKind::ForIn]);
    assert!(sites[1].operand_count > sites[0].operand_count);
    for site in &sites {
        for active in &site.active_loops {
            let interval = program.loop_interval(1, active.acquire).unwrap();
            assert_eq!(
                (active.kind, active.byte_offset),
                (interval.kind, interval.byte_offset)
            );
        }
    }
}
