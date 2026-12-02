use super::*;
use crate::compiler::{Op, PatternOperandKind};

fn artifact(source: &str) -> CompiledArtifact {
    compile_artifact_for_profile(source, ScriptProfile::BindingPatterns)
        .unwrap_or_else(|error| panic!("{source}: {error:?}"))
}

struct Fixture {
    bytes: Vec<u8>,
    functions: usize,
    code: usize,
    decoded: Vec<Vec<(usize, Op)>>,
}

impl Fixture {
    fn new(source: &str) -> Self {
        let bytes = artifact(source).bytes().to_vec();
        let mut reader = Reader(&bytes[56..]);
        let mut constants = reader.section().unwrap();
        let mut table = Vec::new();
        for _ in 0..constants.u32().unwrap() {
            let initial = constants.0;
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
            table.push(&initial[..initial.len() - constants.0.len()]);
        }
        let mut functions = reader.section().unwrap();
        let functions_offset = bytes.len() - functions.0.len() - reader.0.len();
        reader.section().unwrap();
        let code = reader.section().unwrap().0;
        let code_offset = bytes.len() - code.len();
        let decoded = (0..functions.u32().unwrap())
            .map(|_| {
                let start = functions.u32().unwrap() as usize;
                let len = functions.u32().unwrap() as usize;
                let arity = functions.u16().unwrap() as usize;
                functions.take(8).unwrap();
                let flags = functions.u16().unwrap();
                let names = if flags & FORMALS_FLAG != 0 {
                    functions.u32().unwrap();
                    functions.u32().unwrap() as usize
                } else {
                    arity
                };
                functions.take(names * 4).unwrap();
                protection::WireProtection::read(&mut functions, len).unwrap();
                let mut decoded_budget = MAX_BYTES;
                let (ops, offsets) = decode_code(
                    &code[start..start + len],
                    &table,
                    &mut decoded_budget,
                    ScriptProfile::BindingPatterns,
                )
                .unwrap();
                offsets
                    .into_iter()
                    .zip(ops)
                    .map(|(pc, op)| (code_offset + start + pc as usize, op))
                    .collect()
            })
            .collect();
        Self {
            bytes,
            functions: functions_offset,
            code: code_offset,
            decoded,
        }
    }

    fn at(&self, function: usize, predicate: impl Fn(&Op) -> bool) -> usize {
        self.decoded[function]
            .iter()
            .find(|(_, op)| predicate(op))
            .unwrap()
            .0
    }

    #[track_caller]
    fn rejects(&self, edit: impl FnOnce(&mut [u8])) {
        let mut bytes = self.bytes.clone();
        edit(&mut bytes);
        assert_ne!(bytes, self.bytes, "mutation must change the fixture");
        assert!(load_artifact(&bytes).is_err(), "mutation accepted");
    }
}

#[test]
fn nested_paths_and_reference_layout_at_await() {
    let source = "async function f(source, gate) {
        try {
            for (let [x, y] of source) {
                let [...[z = await gate]] = x;
            }
        } catch ({result}) { return result; }
    }";
    let program = load_artifact(artifact(source).bytes()).unwrap();
    let (pc, _) = program.functions()[0]
        .ops
        .iter()
        .enumerate()
        .find(|(_, op)| **op == Op::Await)
        .unwrap();
    let site = program.await_site(1, pc).unwrap();
    assert_eq!(site.active_regions.len(), 1);
    assert_eq!(site.active_loops.len(), 1);
    assert_eq!(site.active_patterns.len(), 2);
    let outer = site.active_patterns[0];
    let inner = site.active_patterns[1];
    assert!(!outer.may_be_open && outer.may_be_done);
    assert!(inner.may_be_open && inner.may_be_done);
    assert_eq!(site.binding_references.len(), 1);
    assert_eq!(
        site.binding_references[0].explicit_scope,
        site.scope_entries.last().copied()
    );
    assert!(program.regions(1)[0].patterned_catch);
}

#[test]
fn checked_source_and_retained_key_layout_at_await() {
    let source = "async function f(source, gate) {
        let { first, [await gate]: last, ...rest } = source;
    }";
    let program = load_artifact(artifact(source).bytes()).unwrap();
    let pc = program.functions()[0]
        .ops
        .iter()
        .position(|op| *op == Op::Await)
        .unwrap();
    let site = program.await_site(1, pc).unwrap();
    assert_eq!(
        site.operand_kinds,
        [
            (0, PatternOperandKind::CheckedSource),
            (1, PatternOperandKind::PropertyKey),
        ]
    );
}

#[test]
fn formal_environment_layout_at_await() {
    for (formal, separate_var) in [("[x]", false), ("[x = 1]", true)] {
        let source = format!("async function f({formal}) {{ var y; let [z = await y] = x; }}");
        let program = load_artifact(artifact(&source).bytes()).unwrap();
        let ops = &program.functions()[0].ops;
        let body = ops
            .iter()
            .position(|op| matches!(op, Op::InstantiateBody(..)))
            .unwrap();
        let pc = ops.iter().position(|op| *op == Op::Await).unwrap();
        let site = program.await_site(1, pc).unwrap();
        let scopes = if separate_var {
            vec![ops.len() + 1, body]
        } else {
            vec![body]
        };
        assert_eq!(site.scope_entries, scopes);
        assert_eq!(site.active_patterns[0].scope_depth, scopes.len());
        assert_eq!(site.binding_references[0].explicit_scope, Some(body));
    }
}

#[test]
fn rejects_malformed_intervals_and_branch_ingress() {
    let fixture = Fixture::new("let [[x = 1]] = value;");
    let outer = fixture.at(0, |op| matches!(op, Op::PatternAcquire(_)));
    let inner_end = fixture.at(0, |op| *op == Op::PatternEnd);
    fixture.rejects(|bytes| {
        bytes[outer + 1..outer + 5]
            .copy_from_slice(&((inner_end - fixture.code) as u32).to_le_bytes())
    });
    fixture.rejects(|bytes| {
        bytes[outer + 1..outer + 5]
            .copy_from_slice(&((outer - fixture.code + 1) as u32).to_le_bytes())
    });
    fixture.rejects(|bytes| bytes[inner_end] = 0x3d);
    fixture.rejects(|bytes| bytes[8..20].copy_from_slice(&MAP_ITERATION_HEADER));

    let fixture = Fixture::new("if (test) { let [x = 1] = value; }");
    let branch = fixture.at(0, |op| matches!(op, Op::JumpIfFalse(_)));
    let target = fixture.at(0, |op| matches!(op, Op::PatternResolve(..)));
    fixture.rejects(|bytes| {
        bytes[branch + 1..branch + 5]
            .copy_from_slice(&((target - fixture.code) as u32).to_le_bytes())
    });
}

#[test]
fn rejects_corrupt_pattern_kinds_and_references() {
    let fixture = Fixture::new("const { a, [key]: b, ...tail } = value;");
    let object = fixture.at(0, |op| *op == Op::PatternObject);
    let key = fixture.at(0, |op| *op == Op::PatternKey);
    let resolve = fixture.at(0, |op| matches!(op, Op::PatternResolve(..)));
    let bind = fixture.at(0, |op| *op == Op::PatternBind);
    let get = fixture.at(0, |op| matches!(op, Op::PatternGet(..)));
    fixture.rejects(|bytes| bytes[object] = 0x3d);
    fixture.rejects(|bytes| bytes[key] = 0x1d);
    fixture.rejects(|bytes| bytes[resolve + 1] = 2);
    fixture.rejects(|bytes| bytes[resolve + 1] = 1);
    fixture.rejects(|bytes| bytes[bind] = 0x23);
    fixture.rejects(|bytes| bytes[get + 1] = 1);
    fixture.rejects(|bytes| bytes[get + 5] = 2);
}

#[test]
fn verifies_catch_openers_and_formal_metadata() {
    let fixture = Fixture::new("try { throw value; } catch ({x}) { x; }");
    let catch = fixture.at(0, |op| matches!(op, Op::CatchEntry(_)));
    fixture.rejects(|bytes| bytes[catch + 5] = 0x3d);

    let fixture = Fixture::new("const f = (a, {b = 1}, ...c) => [a,b,c];");
    let program = load_artifact(&fixture.bytes).unwrap();
    let function = &program.functions()[0];
    assert_eq!(function.parameters, ["a", "b", "c"]);
    assert_eq!(
        function.formals,
        Some(FormalLayout {
            arity: 2,
            fixed: 2,
            has_rest: true,
            contains_expression: true,
        })
    );
    let entry_record = fixture.functions + 4;
    let function_record = entry_record + 20 + 4 + 4;
    let flags = function_record + 18;
    assert_eq!(fixture.bytes[flags], 0b11_1100);
    fixture.rejects(|bytes| bytes[flags] &= !REST_FLAG as u8);
    fixture.rejects(|bytes| bytes[flags] &= !FORMALS_FLAG as u8);
    fixture.rejects(|bytes| bytes[function_record + 20] = 1);
    let finish = fixture.at(1, |op| *op == Op::FinishFormals);
    fixture.rejects(|bytes| bytes[finish] = 0x3d);

    for source in [
        "var [x, x] = value;",
        "async function f() { function x() {} var [x = await gate] = source; }",
        "function f([]) {}",
        "function f(a = 1) {}",
        "function f(...[]) {}",
        "function f([[a], {b = 1}], ...[c]) { return a + b + c; }",
        "async function f({x = 1}) { return await x; }",
        "for (let [x,y] of items) { x; y; }",
        "for (const {x, y} of items) { x; y; }",
        "try { throw value; } catch ({}) {}",
    ] {
        assert!(load_artifact(artifact(source).bytes()).is_ok(), "{source}");
    }
}
