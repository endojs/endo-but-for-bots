use super::{
    spread_tests::{fixture_for_profile, offset},
    *,
};
use crate::compiler::{ExpressionOperandKind, SpreadKind};

const PROFILE: ScriptProfile = ScriptProfile::DerivedClasses;

fn set_u32(bytes: &mut [u8], at: usize, value: usize) {
    bytes[at..at + 4].copy_from_slice(&(value as u32).to_le_bytes());
}

#[test]
fn dead_heritage_requires_one_value_and_its_exact_ingress() {
    let (mut dead, code, ops) = fixture_for_profile(
        "true ? 1 : (class extends (false ? null : null) { ['m']() {} });",
        PROFILE,
    );
    let condition = offset(&ops, |op| *op == Op::Bool(true));
    let branch = offset(&ops, |op| matches!(op, Op::JumpIfFalse(_)));
    dead[code + condition] = 0x3d; // Nop
    dead[code + branch] = 0x26; // Jump
    set_u32(&mut dead, code + branch + 1, branch + 5);
    load_artifact(&dead).unwrap();

    let begin = offset(&ops, |op| matches!(op, Op::DerivedClassBegin { .. }));
    let nested_branch = ops
        .iter()
        .filter(|(_, op)| matches!(op, Op::JumpIfFalse(_)))
        .nth(1)
        .unwrap()
        .0 as usize;
    let commit = offset(&ops, |op| *op == Op::DerivedClassHeritage);
    let end = offset(&ops, |op| *op == Op::ClassEnd);
    let value = offset(&ops, |op| *op == Op::Null);
    for (at, value) in [
        (begin + 18, commit + 1),    // The declared commit has a different role.
        (begin + 1, commit),         // The end must attest the formed slot.
        (begin + 5, 2),              // The constructor entry refers to a member.
        (nested_branch + 1, commit), // Commit requires unique sequential ingress.
        (nested_branch + 1, end),    // Branch would skip formation and member setup.
    ] {
        let mut invalid = dead.clone();
        set_u32(&mut invalid, code + at, value);
        assert!(load_artifact(&invalid).is_err(), "{at} -> {value}");
    }
    let mut invalid = dead;
    invalid[code + value] = 0x3d;
    assert!(load_artifact(&invalid).is_err());
}

fn bypass_script_alternate(bytes: &mut [u8], code: usize, ops: &[(u32, Op)]) {
    let condition = offset(ops, |op| *op == Op::Bool(true));
    let branch = offset(ops, |op| matches!(op, Op::JumpIfFalse(_)));
    bytes[code + condition] = 0x3d; // Nop
    bytes[code + branch] = 0x26; // Jump
    set_u32(bytes, code + branch + 1, branch + 5);
    let (_, _, flags) = function_records(bytes);
    let depth = flags[0] - 4;
    bytes[depth..depth + 2].copy_from_slice(&1u16.to_le_bytes());
}

#[test]
fn dead_heritage_can_branch_over_a_complete_nested_owner() {
    let (mut bytes, code, ops) = fixture_for_profile(
        "true ? 1 : (class extends (false ? (class extends null {}) : B) {});",
        PROFILE,
    );
    bypass_script_alternate(&mut bytes, code, &ops);
    let condition = offset(&ops, |op| *op == Op::Bool(false));
    let branch = ops
        .iter()
        .filter(|(_, op)| matches!(op, Op::JumpIfFalse(_)))
        .nth(1)
        .unwrap()
        .0 as usize;
    bytes[code + condition] = 0x3d; // Nop
    bytes[code + branch] = 0x26; // Jump to the existing alternate.
    load_artifact(&bytes).unwrap();

    let outer_commit = ops
        .iter()
        .rfind(|(_, op)| *op == Op::DerivedClassHeritage)
        .unwrap()
        .0 as usize;
    let mut bypass_commit = bytes.clone();
    set_u32(&mut bypass_commit, code + branch + 1, outer_commit + 1);
    assert!(load_artifact(&bypass_commit).is_err());

    let child_heritage = offset(&ops, |op| *op == Op::Null);
    bytes[code + child_heritage] = 0x21; // Dup would peek below the skipped builder's floor.
    assert!(load_artifact(&bytes).is_err());
}

#[test]
fn dead_heritage_intersects_string_proofs_before_template_concat() {
    let (mut bytes, code, ops) = fixture_for_profile(
        "true ? 1 : (class extends `left ${false ? 'first' : 'second'} right` {});",
        PROFILE,
    );
    bypass_script_alternate(&mut bytes, code, &ops);
    let conversion = offset(&ops, |op| *op == Op::TemplateToString);
    bytes[code + conversion] = 0x3d; // Both producers already prove String.
    load_artifact(&bytes).unwrap();

    let number = offset(&ops, |op| *op == Op::Number(1.0));
    let string = offset(
        &ops,
        |op| matches!(op, Op::String(units) if units.iter().copied().eq("second".encode_utf16())),
    );
    let constant = bytes[code + number + 1..code + number + 5].to_vec();
    bytes[code + string + 1..code + string + 5].copy_from_slice(&constant);
    assert!(load_artifact(&bytes).is_err());
}

#[test]
fn dead_heritage_checks_each_produced_operand_against_the_slot_bound() {
    let parsed = compile_script_for_profile("(class extends null {});", PROFILE).unwrap();
    let opener = 4;
    let first_pop = opener + 1 + 1024;
    let heritage = first_pop + 1024 + 1;
    let end = heritage + 1;
    let mut ops = vec![
        Op::InstantiateBody(Vec::new(), Vec::new(), Vec::new()),
        Op::Undefined,
        Op::SetCompletion,
        Op::Jump((end + 2) as u32),
        Op::DerivedClassBegin {
            end: end as u32,
            constructor: 1,
            binding: None,
            name: crate::compiler::ClassName::Binding,
            heritage: heritage as u32,
        },
    ];
    ops.extend(std::iter::repeat_n(Op::Undefined, 1024));
    ops.extend(std::iter::repeat_n(Op::Pop, 1024));
    ops.extend([
        Op::Null,
        Op::DerivedClassHeritage,
        Op::ClassEnd,
        Op::SetCompletion,
        Op::ReturnScript,
    ]);
    let encode_ops = |ops| {
        let program = ScriptProgram::from_parts(
            ops,
            parsed.functions().to_vec(),
            PROFILE,
            BTreeMap::new(),
            vec![crate::compiler::Protection::default(); 2],
        );
        encode(&program, &[0; 32])
    };
    let (bytes, _) = encode_ops(ops.clone()).unwrap();
    load_artifact(&bytes).unwrap();

    ops[first_pop] = Op::Dup;
    assert!(matches!(encode_ops(ops), Err(WireError::Bounds)));
}

fn function_records(bytes: &[u8]) -> (usize, Vec<usize>, Vec<usize>) {
    let mut envelope = Reader(&bytes[56..]);
    let constants = envelope.section().unwrap();
    let mut entries = envelope.section().unwrap();
    let entries_end = 56 + 4 + constants.0.len() + 4 + entries.0.len();
    let mut offsets = Vec::new();
    let mut flags = Vec::new();
    let total = entries.u32().unwrap();
    for _ in 0..total {
        offsets.push(entries.u32().unwrap() as usize);
        let len = entries.u32().unwrap() as usize;
        let arity = entries.u16().unwrap() as usize;
        entries.take(8).unwrap();
        let flags_at = entries_end - entries.0.len();
        let word = entries.u16().unwrap();
        flags.push(flags_at);
        let params = if word & FORMALS_FLAG != 0 {
            entries.u32().unwrap();
            entries.u32().unwrap() as usize
        } else {
            arity
        };
        entries.take(params * 4).unwrap();
        protection::WireProtection::read(&mut entries, len).unwrap();
    }
    entries.end().unwrap();
    envelope.section().unwrap();
    let code = bytes.len() - envelope.0.len() + 4;
    (code, offsets, flags)
}

#[test]
fn unreferenced_super_call_and_receiver_roles_cannot_be_forged() {
    let artifact = compile_artifact_for_profile(
        "class C extends B { constructor() { return {}; super(null); super[null]; } }",
        PROFILE,
    )
    .unwrap();
    let bytes = artifact.bytes();
    let (code, offsets, flags) = function_records(bytes);
    let program = load_artifact(bytes).unwrap();
    let constructor = &program.functions()[0];
    assert_eq!(
        constructor.class_role,
        Some(ClassRole::ExplicitDerivedConstructor)
    );
    let (ops, instruction_offsets) = decode_code(
        &bytes[code + offsets[1]..],
        &[],
        &mut MAX_BYTES.clone(),
        PROFILE,
    )
    .unwrap();
    let relative =
        |pred: fn(&Op) -> bool| instruction_offsets[ops.iter().position(pred).unwrap()] as usize;
    let entry = code + offsets[1];
    let call_begin = relative(|op| matches!(op, Op::SuperCallBegin { .. }));
    let call = relative(|op| matches!(op, Op::SuperCall(_)));
    let receiver = relative(|op| matches!(op, Op::SuperReceiverBegin { .. }));
    let reference = relative(|op| matches!(op, Op::SuperReference(_)));
    let argument = relative(|op| *op == Op::Null);
    for (at, value) in [
        (entry + call_begin + 1, reference),
        (entry + call + 1, 0),
        (entry + call + 1, 2),
        (entry + receiver + 1, call),
    ] {
        let mut invalid = bytes.to_vec();
        set_u32(&mut invalid, at, value);
        assert!(load_artifact(&invalid).is_err(), "{at} -> {value}");
    }
    let mut invalid = bytes.to_vec();
    invalid[entry + argument] = 0x21; // Dup has unchanged height but reads the snapshot.
    assert!(load_artifact(&invalid).is_err());
    let mut invalid = bytes.to_vec();
    invalid[flags[1] + 1] &= !0x80;
    assert!(load_artifact(&invalid).is_err());
}

#[test]
fn bit_fifteen_is_required_for_each_derived_arrow_creation_edge() {
    let artifact = compile_artifact_for_profile(
        "class C extends B { constructor() { return () => () => this; } }",
        PROFILE,
    )
    .unwrap();
    let bytes = artifact.bytes();
    let (_, _, flags) = function_records(bytes);
    assert_eq!(flags.len(), 4);
    for at in &flags[1..] {
        assert_ne!(bytes[at + 1] & 0x80, 0);
        let mut invalid = bytes.to_vec();
        invalid[at + 1] ^= 0x80;
        assert!(load_artifact(&invalid).is_err());
    }
    for at in &flags[2..] {
        let word = u16::from_le_bytes(bytes[*at..at + 2].try_into().unwrap());
        assert_eq!(word, ARROW_FLAG | DERIVED_RECEIVER_FLAG);
    }
}

#[test]
fn verified_sites_describe_both_class_stages_and_private_receiver_suffixes() {
    let source = "
        async function define() { return class C extends (await parent) { [await key]() {} }; }
        class C extends B {
            constructor() {
                return [
                    () => async () => super(...await argumentsList),
                    async () => super[await key],
                    async () => super[key] += await right,
                    async () => new.target,
                    async () => [this, new.target]
                ];
            }
        }
    ";
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    let program = load_artifact(artifact.bytes()).unwrap();
    let mut stages = Vec::new();
    let mut expression_layouts = Vec::new();
    let mut derived_arrows = 0;
    for (index, function) in program.functions().iter().enumerate() {
        let id = (index + 1) as u32;
        if function.captures_derived_receiver {
            derived_arrows += 1;
            let site = program.derived_arrow_site(id).unwrap();
            assert_eq!(
                program.functions()[site.constructor as usize - 1].class_role,
                Some(ClassRole::ExplicitDerivedConstructor)
            );
            assert!(matches!(
                program.functions()[site.owner as usize - 1].ops[site.op_index],
                Op::MakeFunction(child) | Op::ObjectLiteralMakeNamed(child) if child == id
            ));
        } else {
            assert!(program.derived_arrow_site(id).is_none());
        }
        for (pc, op) in function.ops.iter().enumerate() {
            if !matches!(op, Op::Await) {
                continue;
            }
            let site = program.await_site(id as usize, pc).unwrap();
            if let Some(class) = site.active_classes.first() {
                stages.push(class.preformation);
                assert_eq!(class.next_member, 0);
                assert_eq!(site.scope_entries[class.scope_depth - 1], class.opener);
            }
            if let Some(spread) = site.active_spreads.first() {
                assert_eq!(spread.kind, SpreadKind::SuperCall);
                assert!(site
                    .expression_operands
                    .contains(&(spread.base - 1, ExpressionOperandKind::SuperClassSnapshot,)));
            }
            expression_layouts.push(site.expression_operands);
        }
    }
    assert_eq!(stages, [true, false]);
    assert_eq!(derived_arrows, 5);
    assert!(expression_layouts
        .iter()
        .any(|layout| layout.as_slice() == [(0, ExpressionOperandKind::DerivedSuperReceiver)]));
    assert!(expression_layouts.iter().any(|layout| layout.as_slice()
        == [
            (0, ExpressionOperandKind::DerivedSuperReceiver),
            (1, ExpressionOperandKind::CanonicalSuperBase),
            (2, ExpressionOperandKind::PropertyKey)
        ]));
}
