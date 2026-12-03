use super::*;
use crate::compiler::PatternAssignmentReference::{Private, Public, Super};

const PROFILE: ScriptProfile = ScriptProfile::AssignmentPatterns;

#[test]
fn expressions_and_sync_heads_round_trip_as_profile_42() {
    for source in [
        "let x, rest, y; ([{x}, , ...[y, ...rest]] = rhs);",
        "let x, rest; outer: for ([x, ...rest] of rows) {continue outer;}",
        "let x, rest; for ([x, ...rest] in mapping) {break;}",
        "({[sourceKey()]: receiver()[targetKey()] = fallback(), ...out.tail} = source());",
        "function f(x = ([name] = source)) { return x; }",
        "class C { #x; m() { ({x: this.#x, ...this.#x} = source); } }",
        "class C { m() { return; ({x: super[k] = ([name] = other), ...super.rest} = source); } }",
        "class C { m() { return; [super[k] = ([name] = other)] = source; } }",
        "class C { m() { return; [super[k] = ({y: dst.y} = other)] = source; } }",
        "class C { m() { return; super.x; super.y(); super.z += 1; delete super.w; } }",
        "class C extends B { constructor() { super(); ({x: super[k] = ([name] = other)} = source); } }",
        "class C extends B { constructor() { super(); [super[k] = ([name] = other)] = source; } }",
        "class C extends B { constructor() { super(); return; [super[k] = ([name] = other)] = source; } }",
        "class C extends B { constructor() { super(); return; [super[k] = ({y: dst.y} = other)] = source; } }",
        "async function f() { ({x: receiver[key] = await wait()} = source); }",
        "function* f() { ([x = yield 1] = source); }",
        "async function* f() { ([x = await wait()] = source); }",
        "let x; for ([x = 'p' in Object] of rows) {}",
        "let x; for ({[key in obj]: x} in mapping) {}",
        "let x; for ([x] = rows;;) {break;}",
        "let x; let obj = { x: ([x] = rows), ...other };",
        "let x; ({x: ({}).p, z: ([])[0]} = rhs);",
        "let x; ([x = `a${f({p: 1})}b`] = rhs);",
    ] {
        let artifact = compile_artifact_for_profile(source, PROFILE)
            .unwrap_or_else(|error| panic!("{source}: {error:?}"));
        let bytes = artifact.bytes();
        assert_eq!(&bytes[8..20], &[2, 0, 42, 0, 1, 0, 0, 0, 0, 0, 0, 0]);
        let program = load_artifact(bytes).unwrap_or_else(|error| panic!("{source}: {error:?}"));
        assert_eq!(program.profile(), PROFILE);
        assert!(matches!(
            decode_artifact(bytes, Some(ScriptProfile::AsyncGenerators)),
            Err(WireError::Incompatible)
        ));
    }
    assert!(matches!(
        compile_artifact_for_profile("([x] = source);", ScriptProfile::AsyncGenerators),
        Err(ProgramError::Compile(CompileError::Unsupported))
    ));
    assert!(matches!(
        compile_artifact_for_profile("for ([x] of values) {}", ScriptProfile::AsyncGenerators),
        Err(ProgramError::Compile(CompileError::Unsupported))
    ));
}

#[test]
fn cover_refinement_rejects_invalid_targets_in_dead_code() {
    for source in [
        "([{x: eval}] = rhs);",
        "([{arguments}] = rhs);",
        "for ({x: a?.b} in obj) {}",
        "function f() { return; ([x, ...rest,] = rhs); }",
        "function f() { return; ([...rest = fallback] = rhs); }",
        "function f() { return; ({...{x}} = rhs); }",
        "function f() { return; ({...rest,} = rhs); }",
        "function f() { return; ([( [x] )] = rhs); }",
        "function f() { return; (([x]) = rhs); }",
        "function f() { return; for (([x]) of rhs) {} }",
        "function f() { return; for ((this) of rhs) {} }",
        "class C { static { ({await} = rhs); } }",
        "function f() { return; for ([a + b] of rhs) {} }",
        "function f() { return; ({ m() {} } = rhs); }",
        "function* f() { ([yield] = rhs); }",
        r"async function f() { ({x: \u0061wait} = rhs); }",
        "class C { m() { return; ({x: this.#absent} = rhs); } }",
    ] {
        let error = compile_script_for_profile(source, PROFILE).unwrap_err();
        assert!(
            matches!(
                error,
                CompileError::AssignmentPatternSyntax
                    | CompileError::ClassSyntax
                    | CompileError::GeneratorSyntax
                    | CompileError::OptionalChainSyntax
                    | CompileError::ForInSyntax { .. }
            ),
            "{source}: {error:?}"
        );
    }
    for source in [
        "({__proto__: x, __proto__: y} = rhs);",
        "let x; ([(x),] = rhs);",
        "let obj; ({ x: obj.x, ...obj.rest } = rhs);",
        "let obj; ([...{x: obj.x}] = rhs);",
        "let x; ([...x, 1]); ({...x, y: 1});",
        "let x; ([] = ([x,] = rhs)); ({} = rhs);",
    ] {
        compile_artifact_for_profile(source, PROFILE)
            .unwrap_or_else(|error| panic!("{source}: {error:?}"));
    }
}

#[test]
fn target_operands_are_retained_and_only_identifier_references_name_defaults() {
    let program = compile_script_for_profile(
        "([first = (function(){}), (second) = function(){}] = rhs); \
         ({[sourceKey()]: receiver()[targetKey()] = fallback(), ...out.tail} = source());",
        PROFILE,
    )
    .unwrap();
    assert_eq!(
        program.functions()[0].name,
        "first".encode_utf16().collect::<Vec<_>>()
    );
    assert!(program.functions()[1].name.is_empty());
    let ops = program.ops();
    let get = ops
        .iter()
        .position(|op| *op == Op::PatternGetWithReference(0, true, Public))
        .unwrap();
    assert!(matches!(&ops[get - 8..get], [
        Op::Call(0), Op::PatternKey,
        Op::Undefined, Op::Load(receiver), Op::Call(0),
        Op::Undefined, Op::Load(target_key), Op::Call(0),
    ] if receiver == "receiver" && target_key == "targetKey"));
    let Op::JumpIfFalse(write) = ops[get + 4] else {
        panic!("expected default decision");
    };
    assert_eq!(ops[write as usize], Op::Set);
    assert_eq!(ops[get + 1], Op::Dup);
    assert!(ops.contains(&Op::PatternObjectRestWithReference(1, Public)));
    assert!(ops
        .windows(2)
        .any(|ops| matches!(ops, [Op::Dup, Op::PatternAcquire(_)])));
}

#[test]
fn existing_selectors_keep_their_exact_wire_bytes() {
    for (op, bytes) in [
        (
            Op::PatternGetWithReference(1, true, Private),
            &[0x4c, 1, 0, 0, 0x40, 1][..],
        ),
        (
            Op::PatternObjectRestWithReference(3, Public),
            &[0x4d, 3, 0, 0, 0x80],
        ),
        (
            Op::PatternGetWithReference(1023, false, Super),
            &[0x4c, 255, 3, 0, 0xc0, 0],
        ),
    ] {
        for profile in [
            ScriptProfile::AsyncIteration,
            ScriptProfile::AsyncGenerators,
            PROFILE,
        ] {
            assert_eq!(
                encode_code(std::slice::from_ref(&op), &BTreeMap::new(), profile)
                    .unwrap()
                    .0,
                bytes
            );
            assert_eq!(
                decode_code(bytes, &[], &mut 0, profile)
                    .unwrap()
                    .0
                    .as_slice(),
                std::slice::from_ref(&op)
            );
        }
        assert!(encode_code(
            &[op],
            &BTreeMap::new(),
            ScriptProfile::OptionalChainsAndLogicalAssignment
        )
        .is_err());
    }
}

#[test]
fn verifier_rejects_a_mismatched_write_in_reachable_and_dead_patterns() {
    for source in [
        "flag && ({x: obj[key] = init()} = source);",
        "function f() {return; ({x: obj[key] = init()} = source);}",
        "class C {#x; m() {return; ({x: this.#x} = source);}}",
        "class C {m() {return; ({x: super[key]} = source);}}",
    ] {
        let mut bytes = compile_artifact_for_profile(source, PROFILE)
            .unwrap()
            .bytes()
            .to_vec();
        let mut body = Reader(&bytes[56..]);
        let mut constants = body.section().unwrap();
        let table: Vec<_> = (0..constants.u32().unwrap())
            .map(|_| {
                let initial = constants.0;
                match constants.byte().unwrap() {
                    1 => constants.take(8).unwrap(),
                    2 => {
                        let units = constants.u32().unwrap() as usize;
                        constants.take(units * 2).unwrap()
                    }
                    _ => unreachable!(),
                };
                &initial[..initial.len() - constants.0.len()]
            })
            .collect();
        let mut functions = body.section().unwrap();
        body.section().unwrap();
        let code = body.section().unwrap().0;
        let mut entry = 0;
        assert!(functions.u32().unwrap() >= 1);
        let mut corrupt_write = None;
        let mut corrupt_jump = None;
        while entry < code.len() {
            let offset = functions.u32().unwrap() as usize;
            assert_eq!(entry, offset);
            let length = functions.u32().unwrap() as usize;
            // The fixtures have no formal parameters.
            functions.take(12).unwrap();
            protection::WireProtection::read(&mut functions, length).unwrap();
            let (ops, offsets) = decode_code(
                &code[entry..entry + length],
                &table,
                &mut MAX_BYTES.clone(),
                PROFILE,
            )
            .unwrap();
            let Some(write) = ops.iter().position(|op| {
                matches!(
                    op,
                    Op::Set | Op::PrivateSet { mode: 0, .. } | Op::SuperFinish(0)
                )
            }) else {
                entry += length;
                continue;
            };
            let function_code = bytes.len() - code.len() + entry;
            corrupt_write = Some(function_code + offsets[write + 1] as usize);
            if source.starts_with("flag") {
                let extract = ops
                    .iter()
                    .position(|op| op.pattern_assignment_reference().is_some())
                    .unwrap();
                let outside_branch = ops[..extract]
                    .iter()
                    .position(|op| matches!(op, Op::JumpIfFalse(_)))
                    .unwrap();
                corrupt_jump = Some((
                    function_code + offsets[outside_branch] as usize + 1,
                    offsets[extract + 1],
                ));
            }
            break;
        }
        if let Some((jump, target)) = corrupt_jump {
            let mut invalid = bytes.clone();
            invalid[jump..jump + 4].copy_from_slice(&target.to_le_bytes());
            assert!(
                matches!(load_artifact(&invalid), Err(WireError::ControlFlow)),
                "jump crosses held reference ownership: {source}"
            );
        }
        // Replacing the required Pop keeps the Code encoding well formed.
        bytes[corrupt_write.unwrap()] = 0x3d; // Nop
        assert!(
            matches!(load_artifact(&bytes), Err(WireError::ControlFlow)),
            "{source}"
        );
    }
}
