use pigiron::{
    compiler::{CompletionKind, Op, PendingSignature, Phase},
    program_wire::{
        compile_artifact_for_profile, load_artifact, CompiledArtifact, ProgramError, ScriptProfile,
        WireError,
    },
};

const PROFILE: ScriptProfile = ScriptProfile::Iterators;

fn compile(source: &str) -> CompiledArtifact {
    compile_artifact_for_profile(source, PROFILE)
        .unwrap_or_else(|error| panic!("{source}\n{error:?}"))
}

fn read_u32(bytes: &[u8], offset: usize) -> usize {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap()) as usize
}

fn replace_u32(bytes: &mut [u8], offset: usize, value: usize) {
    bytes[offset..offset + 4].copy_from_slice(&(value as u32).to_le_bytes());
}

fn first_record(bytes: &[u8]) -> usize {
    68 + read_u32(bytes, 56)
}

fn code_start(bytes: &[u8]) -> usize {
    let mut offset = 56;
    for _ in 0..3 {
        offset += 4 + read_u32(bytes, offset);
    }
    offset + 4
}

#[test]
fn admits_contextual_heads_and_checks_strict_errors_in_dead_source() {
    for source in [
        "let of; for (of of []) ; for (let of of []) ;",
        "for (const x of ((xs))) { let x; }",
        "for (const x of arguments) ;",
        "for ((async) of []) ;",
        "for (receiver[key()] of (xs, ys)) ;",
        "for (let x of ('a' in xs ? ys : zs)) { x in ys; } 'a' in zs;",
        "for (x of flag ? left : right) ;",
        "switch (0) { case 0: for (let x of xs) break; default: 1; }",
        "while (true) { target: { if (flag) break target; } break; }",
        "target: do { break target; } while (false);",
        "target: for (let i = 0; i < 2; i++) { continue target; }",
        "function f() { return x; for (var x of []) ; }",
    ] {
        load_artifact(compile(source).bytes()).unwrap();
    }
    let program =
        load_artifact(compile("function f() { return x; for (var x of []) ; }").bytes()).unwrap();
    assert!(matches!(
        &program.functions()[0].ops[0],
        Op::InstantiateBody(_, _, vars) if vars == &["x"]
    ));

    for source in [
        "for (let x = 1 of xs) ;",
        "for (var x, y of xs) ;",
        "for (var x of xs, ys) ;",
        "for (let x of xs) { if (false) var x; }",
        "for (let x of xs) { for (var x of ys) ; }",
        "let x; if (false) for (var x of xs) ;",
        "for (eval of xs) ;",
        "for (var arguments of xs) ;",
        "for (async of xs) ;",
        "for (let.x of xs) ;",
        "for (const eval of xs) ;",
        "for (x + y of xs) ;",
        "for (x \\u006ff xs) ;",
        "for (let [x] of xs) ;",
        "for (x in xs) ;",
        "async function f() { for await (const x of xs) ; }",
        "async function f() { for (var await of xs) ; }",
        "function f() { return; break missing; }",
        "loop: loop: for (x of xs) continue loop;",
        "exit: { for (x of xs) continue exit; }",
        "loop: for (x of xs) { function f() { break loop; } }",
        "named: function f() {}",
        "named: async function f() {}",
    ] {
        assert!(
            matches!(
                compile_artifact_for_profile(source, PROFILE),
                Err(ProgramError::Compile(_))
            ),
            "{source}",
        );
    }

    let artifact = compile("for (x of xs) ;");
    let mut earlier = artifact.bytes().to_vec();
    let old = compile_artifact_for_profile("0;", ScriptProfile::Bindings).unwrap();
    earlier[8..20].copy_from_slice(&old.bytes()[8..20]);
    assert_eq!(load_artifact(&earlier), Err(WireError::Incompatible));
}

#[test]
fn records_iterators_and_pending_completions_at_each_reachable_await() {
    let artifact = compile(
        "async function f() {
           outer: again: for (let x of ((xs))) {
             for (obj[await key] of await inner) {
               try { maybe(); continue again; } finally { await pause; }
             }
           }
         }",
    );
    let program = load_artifact(artifact.bytes()).unwrap();
    let ops = &program.functions()[0].ops;
    assert!(ops.contains(&Op::ForOfHeadName("xs".into())));
    assert!(ops.contains(&Op::ForOfSetMember));
    let sites: Vec<_> = ops
        .iter()
        .enumerate()
        .filter(|(_, op)| **op == Op::Await)
        .map(|(pc, _)| program.await_site(1, pc).unwrap())
        .collect();
    assert_eq!(
        sites
            .iter()
            .map(|site| (site.active_loops.len(), site.operand_count))
            .collect::<Vec<_>>(),
        [(1, 0), (2, 2), (2, 0)]
    );
    assert_eq!(sites[0].active_loops[0], sites[2].active_loops[0]);
    let inner = sites[2].active_loops[1];
    assert_eq!(inner, sites[1].active_loops[1]);
    assert!(inner.completion_depth > sites[2].active_loops[0].completion_depth);
    let code = code_start(artifact.bytes())
        + read_u32(artifact.bytes(), first_record(artifact.bytes()) + 4);
    assert_eq!(artifact.bytes()[code + inner.byte_offset as usize], 0x41);
    let outer = program
        .for_of_loop(1, sites[2].active_loops[0].acquire)
        .unwrap();
    let Op::ReceiveTransfer(target, _) = ops[outer.continue_entry] else {
        panic!("missing Continue sink");
    };
    assert_eq!(sites[2].active_regions[0].phase, Phase::Finally);
    assert!(sites[2].allows_pending(&[PendingSignature {
        region: 0,
        kind: CompletionKind::Continue,
        target: Some(target as usize),
    }]));
    assert!(sites[2].allows_pending(&[PendingSignature {
        region: 0,
        kind: CompletionKind::Throw,
        target: None,
    }]));
}

#[test]
fn rejects_invalid_loop_entries_sinks_and_saved_slots() {
    let artifact = compile("if (flag) for (x of xs) { 1; }");
    let bytes = artifact.bytes();
    let program = load_artifact(bytes).unwrap();
    let acquire = program
        .ops()
        .iter()
        .position(|op| matches!(op, Op::ForOfAcquire(_)))
        .unwrap();
    let loop_sites = program.for_of_loop(0, acquire).unwrap();
    let code = code_start(bytes);
    let at = code + loop_sites.byte_offset as usize;
    let exit = read_u32(bytes, at + 1);
    assert_eq!(bytes[at + 5], 0x42);
    assert_eq!(bytes[code + exit - 1], 0x43);
    assert_eq!(bytes[code + exit - 7], 0x3c);
    let branch = code + 13 + 1 + 5;
    assert_eq!(bytes[branch], 0x27);
    for destination in [
        loop_sites.byte_offset as usize + 5,
        exit - 1,
        exit - 7,
        exit,
    ] {
        let mut malformed = bytes.to_vec();
        replace_u32(&mut malformed, branch + 1, destination);
        assert_eq!(load_artifact(&malformed), Err(WireError::ControlFlow));
    }

    let table = first_record(bytes) + 20 + 4 + 4;
    assert_eq!(read_u32(bytes, table - 4), 2);
    let mut wrong_completion_depth = bytes.to_vec();
    replace_u32(&mut wrong_completion_depth, table + 12, 2);
    assert_eq!(
        load_artifact(&wrong_completion_depth),
        Err(WireError::ControlFlow)
    );

    let mut overwritten_saved_v = bytes.to_vec();
    let pop = at + 5 + 1 + 5;
    assert_eq!(bytes[pop], 0x23);
    overwritten_saved_v[pop] = 0x2c;
    assert_eq!(
        load_artifact(&overwritten_saved_v),
        Err(WireError::ControlFlow)
    );
}

#[test]
fn rejects_unreachable_loop_marker_and_exit_corruption() {
    let artifact = compile("function f() { return; if (flag) for (x of xs) ; }");
    let bytes = artifact.bytes();
    let program = load_artifact(bytes).unwrap();
    let acquire = program.functions()[0]
        .ops
        .iter()
        .position(|op| matches!(op, Op::ForOfAcquire(_)))
        .unwrap();
    let loop_sites = program.for_of_loop(1, acquire).unwrap();
    let function_code = code_start(bytes) + read_u32(bytes, first_record(bytes) + 4);
    let at = function_code + loop_sites.byte_offset as usize;
    let exit = read_u32(bytes, at + 1);
    for marker in [at + 5, function_code + exit - 1] {
        let mut malformed = bytes.to_vec();
        malformed[marker] = 0x3d;
        assert_eq!(load_artifact(&malformed), Err(WireError::ControlFlow));
    }
    let mut malformed = bytes.to_vec();
    replace_u32(&mut malformed, at + 1, loop_sites.byte_offset as usize + 5);
    assert_eq!(load_artifact(&malformed), Err(WireError::ControlFlow));

    let branch = function_code + 13 + 2 + 1 + 5;
    assert_eq!(bytes[branch], 0x27);
    let mut malformed = bytes.to_vec();
    replace_u32(
        &mut malformed,
        branch + 1,
        loop_sites.byte_offset as usize + 5,
    );
    assert_eq!(load_artifact(&malformed), Err(WireError::ControlFlow));
}

#[test]
fn rejects_a_transfer_sink_that_overwrites_the_live_loop_accumulator() {
    let artifact = compile("for (x of xs) { out: { break out; } }");
    let bytes = artifact.bytes();
    let table = first_record(bytes) + 20 + 4 + 4;
    assert_eq!(read_u32(bytes, table - 4), 3);
    let label_depth = read_u32(bytes, table + 12);
    let v_slot = read_u32(bytes, table + 2 * 20 + 12);
    assert!(v_slot < label_depth);
    let mut malformed = bytes.to_vec();
    replace_u32(&mut malformed, table + 16, v_slot);
    assert_eq!(load_artifact(&malformed), Err(WireError::ControlFlow));
}

#[test]
fn verifies_head_name_opener_and_competing_loop_sinks() {
    let artifact = compile("for (let x of ((xs))) ; for (let y of ys) ;");
    let bytes = artifact.bytes();
    let program = load_artifact(bytes).unwrap();
    let mut sites = program
        .ops()
        .iter()
        .enumerate()
        .filter(|(_, op)| matches!(op, Op::ForOfAcquire(_)))
        .map(|(pc, _)| program.for_of_loop(0, pc).unwrap());
    let first = sites.next().unwrap();
    let second = sites.next().unwrap();
    let code = code_start(bytes);
    let first_at = code + first.byte_offset as usize;
    let second_at = code + second.byte_offset as usize;

    let mut duplicate_sink = bytes.to_vec();
    replace_u32(
        &mut duplicate_sink,
        first_at + 1,
        read_u32(bytes, second_at + 1),
    );
    assert_eq!(load_artifact(&duplicate_sink), Err(WireError::ControlFlow));

    assert_eq!(bytes[first_at - 5], 0x44);
    assert_eq!(bytes[first_at - 6], 1);
    let mut immutable_head_scope = bytes.to_vec();
    immutable_head_scope[first_at - 6] = 0;
    assert_eq!(
        load_artifact(&immutable_head_scope),
        Err(WireError::ControlFlow)
    );
}
