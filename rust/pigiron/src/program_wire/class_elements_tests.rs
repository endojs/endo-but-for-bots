use super::*;

const PROFILE: ScriptProfile = ScriptProfile::PublicClassElements;

fn marker() -> Op {
    Op::InstantiateBody(Vec::new(), Vec::new(), Vec::new())
}

fn function(role: Option<ClassRole>, result: Op) -> Function {
    Function {
        name: Vec::new(),
        parameters: Vec::new(),
        formals: None,
        ops: vec![marker(), result, Op::ReturnFunction],
        is_async: false,
        is_generator: false,
        has_self_binding: false,
        is_arrow: false,
        captures_new_target: false,
        captures_derived_receiver: false,
        method: None,
        inherits_home: false,
        class_role: role,
    }
}

fn artifact(ops: Vec<Op>, functions: Vec<Function>) -> Result<Vec<u8>, WireError> {
    let protection = vec![crate::compiler::Protection::default(); functions.len() + 1];
    let program = ScriptProgram::from_parts(ops, functions, PROFILE, BTreeMap::new(), protection);
    encode(&program, &[0; 32]).map(|(bytes, _)| bytes)
}

fn sections(bytes: &[u8]) -> (&[u8], &[u8]) {
    let mut reader = Reader(&bytes[56..]);
    reader.section().unwrap();
    let rows = reader.section().unwrap().0;
    reader.section().unwrap();
    let code = reader.section().unwrap().0;
    (rows, code)
}

fn program_with(elements: Vec<Op>) -> Vec<Op> {
    let mut ops = vec![
        marker(),
        Op::ClassBegin {
            end: (elements.len() + 2) as u32,
            constructor: 1,
            binding: None,
            name: crate::compiler::ClassName::Binding,
        },
    ];
    ops.extend(elements);
    ops.extend([Op::ClassEnd, Op::SetCompletion, Op::ReturnScript]);
    ops
}

fn literal(initializer: Option<u32>, is_static: bool) -> Op {
    Op::ClassField {
        initializer,
        is_static,
        key: Some(vec![u16::from(b'x')]),
    }
}

fn replace_u32(bytes: &mut [u8], offset: usize, value: u32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

#[test]
fn complete_profile37_wire_fixture_and_role_checks() {
    let bytes = artifact(
        program_with(vec![literal(Some(2), false), Op::ClassStaticBlock(3)]),
        vec![
            function(Some(ClassRole::DefaultConstructor), Op::Undefined),
            function(Some(ClassRole::FieldInitializer), Op::This),
            function(Some(ClassRole::StaticBlock), Op::Undefined),
        ],
    )
    .unwrap();
    assert_eq!(&bytes[8..20], &[2, 0, 37, 0, 1, 0, 0, 0, 0, 0, 0, 0]);
    let (rows, code) = sections(&bytes);
    assert_eq!(
        &code[..49],
        &[
            0x3e, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x71, 0x2e, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0,
            0, 0, 0, 0, 0, 0x7b, 2, 0, 0, 0, 0, 1, 0, 0, 0, 0x7c, 3, 0, 0, 0, 0x74, 0x2e, 0x2f,
        ]
    );
    assert_eq!(&code[49..64], &DEFAULT_CONSTRUCTOR_BODY);
    assert_eq!(
        &code[64..79],
        &[0x3e, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x14, 0x31]
    );
    assert_eq!(&code[79..], &DEFAULT_CONSTRUCTOR_BODY);
    assert_eq!(
        &rows[60..88],
        &[
            0x40, 0, 0, 0, 0x0f, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            0
        ]
    );
    assert_eq!(
        &rows[88..],
        &[
            0x4f, 0, 0, 0, 0x0f, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            0
        ]
    );

    let decoded = load_artifact(&bytes).unwrap();
    let plan = decoded.class_element_plan(0, 1).unwrap();
    assert_eq!(plan.discovery, [2, 3]);
    assert_eq!(plan.instance_fields, [2]);
    assert_eq!(plan.static_elements, [3]);
    assert_eq!(plan.computed_prefix(2), Some(&[][..]));
    assert_eq!(decoded.class_private_site(2).unwrap().site, 2);
    assert_eq!(decoded.class_private_site(3).unwrap().site, 3);
    assert!(matches!(
        decode_artifact(&bytes, Some(ScriptProfile::ArgumentsObject)),
        Err(WireError::Incompatible)
    ));

    let rows_start = rows.as_ptr() as usize - bytes.as_ptr() as usize;
    let code_start = bytes.len() - code.len();
    for (offset, byte) in [
        (8, 1),                    // wire
        (10, 36),                  // profile
        (12, 2),                   // goal
        (14, 1),                   // reserved
        (rows_start + 4 + 16, 1),  // root role
        (rows_start + 60 + 8, 1),  // private arity
        (rows_start + 60 + 10, 1), // private name
        (rows_start + 60 + 16, 3), // unknown role
        (rows_start + 60 + 16, 2), // mismatched role
        (rows_start + 60 + 18, 1), // private async flag
        (code_start + 13 + 13, 3), // mode 3 outside a field entry
        (code_start + 32, 1),      // initializer selects constructor
        (code_start + 36, 4),      // field flags
        (code_start + 37, 0),      // missing literal
        (code_start + 42, 0),      // missing block entry
        (code_start + 42, 2),      // block selects field entry
        (code_start + 92, 0x14),   // static block must end with Undefined
    ] {
        let mut invalid = bytes.clone();
        invalid[offset] = byte;
        assert!(
            load_artifact(&invalid).is_err(),
            "mutation at {offset} to {byte}"
        );
    }
}

#[test]
fn private_naming_edge_and_selected_arrow_roots() {
    let mut child = function(None, Op::LoadNewTarget);
    child.is_arrow = true;
    child.captures_new_target = true;
    let bytes = artifact(
        program_with(vec![literal(Some(3), false)]),
        vec![
            function(Some(ClassRole::DefaultConstructor), Op::Undefined),
            child,
            function(
                Some(ClassRole::FieldInitializer),
                Op::ClassFieldMakeNamed(2),
            ),
        ],
    )
    .unwrap();
    let (_, code) = sections(&bytes);
    let named = code.iter().position(|byte| *byte == 0x7d).unwrap();
    assert_eq!(&code[named..named + 5], &[0x7d, 2, 0, 0, 0]);
    let program = load_artifact(&bytes).unwrap();
    assert!(program.class_arrow_new_target_is_synthetic(2));
    assert!(program.class_arrow_home(2).is_none());

    let mut invalid = bytes.clone();
    replace_u32(&mut invalid, bytes.len() - code.len() + named + 1, 3);
    assert!(load_artifact(&invalid).is_err());
}

#[test]
fn computed_class_field_progress_excludes_computed_methods_and_nested_elements() {
    let body =
        "{ [true ? 'a' : 'b']; ['m']() {} static ['s']; static {} q = class { ['nested']; }; }";
    let source = format!("(class {body});");
    let bytes = compile_artifact_for_profile(&source, PROFILE).unwrap();
    let program = load_artifact(bytes.bytes()).unwrap();
    let opener = program
        .ops()
        .iter()
        .position(|op| matches!(op, Op::ClassBegin { .. }))
        .unwrap();
    let plan = program.class_element_plan(0, opener).unwrap();
    assert_eq!(plan.discovery.len(), 5);
    assert_eq!(plan.computed_fields, [plan.discovery[0], plan.discovery[2]]);
    assert_eq!(plan.computed_static_fields, [plan.discovery[2]]);
    assert_eq!(plan.instance_fields, [plan.discovery[0], plan.discovery[4]]);
    assert_eq!(plan.static_elements, [plan.discovery[2], plan.discovery[3]]);
    for (ordinal, count) in [0, 1, 1, 2, 2, 2].into_iter().enumerate() {
        assert_eq!(
            plan.computed_prefix(ordinal),
            Some(&plan.computed_fields[..count])
        );
    }
    let branch = program
        .ops()
        .iter()
        .position(|op| matches!(op, Op::JumpIfFalse(_)))
        .unwrap();
    let first_field = program.class_site_offset(0, plan.discovery[0]).unwrap();
    let (_, code) = sections(bytes.bytes());
    let branch_offset = code.iter().position(|byte| *byte == 0x27).unwrap();
    assert!(matches!(program.ops()[branch], Op::JumpIfFalse(_)));
    let mut invalid = bytes.bytes().to_vec();
    replace_u32(
        &mut invalid,
        bytes.bytes().len() - code.len() + branch_offset + 1,
        first_field,
    );
    assert!(matches!(
        load_artifact(&invalid),
        Err(WireError::ControlFlow)
    ));
}

#[test]
fn ordinary_named_target_and_absent_initializer_match_wire_words() {
    let bytes = artifact(
        program_with(vec![literal(None, false)]),
        vec![function(Some(ClassRole::DefaultConstructor), Op::Undefined)],
    )
    .unwrap();
    assert_eq!(
        &sections(&bytes).1[31..41],
        &[0x7b, 0, 0, 0, 0, 0, 1, 0, 0, 0]
    );
    let mut block_ops = program_with(vec![Op::ClassStaticBlock(1)]);
    let Op::ClassBegin { constructor, .. } = &mut block_ops[1] else {
        unreachable!();
    };
    *constructor = 2;
    let bytes = artifact(
        block_ops,
        vec![
            function(Some(ClassRole::StaticBlock), Op::Undefined),
            function(Some(ClassRole::DefaultConstructor), Op::Undefined),
        ],
    )
    .unwrap();
    assert_eq!(&sections(&bytes).1[31..36], &[0x7c, 1, 0, 0, 0]);
    load_artifact(&bytes).unwrap();

    let bytes = artifact(
        program_with(vec![literal(Some(3), false)]),
        vec![
            function(Some(ClassRole::DefaultConstructor), Op::Undefined),
            function(None, Op::Undefined),
            function(
                Some(ClassRole::FieldInitializer),
                Op::ClassFieldMakeNamed(2),
            ),
        ],
    )
    .unwrap();
    let (_, code) = sections(&bytes);
    assert_eq!(&code[87..92], &[0x7d, 2, 0, 0, 0]);
    load_artifact(&bytes).unwrap();
}

#[test]
fn lexical_home_and_new_target_follow_independent_arrow_roots() {
    let source = "(class { f = () => () => super.x; static { (() => new.target); } });";
    let artifact = compile_artifact_for_profile(source, PROFILE).unwrap();
    let program = load_artifact(artifact.bytes()).unwrap();
    let mut homes = 0;
    let mut new_targets = 0;
    for (index, entry) in program.functions().iter().enumerate() {
        let id = index as u32 + 1;
        if let Some(site) = program.class_arrow_home(id) {
            assert!(entry.inherits_home);
            assert!(!site.is_static);
            assert_eq!(
                program.class_element_owner(site.owner, site.site),
                Some(site.opener)
            );
            assert!(!program.class_arrow_new_target_is_synthetic(id));
            homes += 1;
        }
        if program.class_arrow_new_target_is_synthetic(id) {
            assert!(entry.captures_new_target);
            assert!(program.class_arrow_home(id).is_none());
            new_targets += 1;
        }
    }
    assert_eq!((homes, new_targets), (2, 1));

    let mut functions = program.functions().to_vec();
    let outer = functions
        .iter()
        .find_map(|entry| match entry.ops.get(1) {
            Some(Op::ClassFieldMakeNamed(id)) => Some(*id),
            _ => None,
        })
        .unwrap();
    let field = functions
        .iter_mut()
        .find(|entry| entry.class_role == Some(ClassRole::FieldInitializer))
        .unwrap();
    field.ops.splice(1..1, [Op::MakeFunction(outer), Op::Pop]);
    let protection = (0..functions.len() + 1)
        .map(|id| crate::compiler::Protection {
            regions: program.regions(id).to_vec(),
            destinations: program.destinations(id).to_vec(),
            ..crate::compiler::Protection::default()
        })
        .collect();
    let repeated = ScriptProgram::from_parts(
        program.ops().to_vec(),
        functions,
        PROFILE,
        BTreeMap::new(),
        protection,
    );
    assert!(matches!(
        encode(&repeated, &[0; 32]),
        Err(WireError::Format)
    ));
}

#[test]
fn dead_base_class_still_proves_field_key_operand() {
    use super::spread_tests::{fixture_for_profile, offset};
    let (mut bytes, code, ops) = fixture_for_profile("true ? 1 : (class { ['x']; });", PROFILE);
    let branch = offset(&ops, |op| matches!(op, Op::JumpIfFalse(_)));
    let cond = offset(&ops, |op| *op == Op::Bool(true));
    bytes[code + cond] = 0x3d; // Nop
    bytes[code + branch] = 0x26; // Jump to the consequent.
    replace_u32(&mut bytes, code + branch + 1, (branch + 5) as u32);
    load_artifact(&bytes).unwrap();

    let literal = offset(&ops, |op| matches!(op, Op::String(_)));
    bytes[code + literal] = 0x26; // Same-width jump around the key expression.
    let key = offset(&ops, |op| *op == Op::ClassKey);
    replace_u32(&mut bytes, code + literal + 1, key as u32);
    assert!(matches!(load_artifact(&bytes), Err(WireError::ControlFlow)));
}
