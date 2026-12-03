use super::*;
use crate::compiler::{Binding, PrivateCapture};

const PROFILE: ScriptProfile = ScriptProfile::PrivateClassElements;

fn name(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn artifact(source: &str) -> ScriptProgram {
    let compiled = compile_artifact_for_profile(source, PROFILE).unwrap();
    assert_eq!(
        &compiled.bytes()[8..20],
        &[2, 0, 38, 0, 1, 0, 0, 0, 0, 0, 0, 0]
    );
    let program = load_artifact(compiled.bytes()).unwrap();
    assert_eq!(
        encode(&program, &program.source_digest().unwrap())
            .unwrap()
            .0,
        compiled.bytes()
    );
    program
}

#[test]
fn exact_private_instruction_bytes_and_profile_gate() {
    let x = name("#x");
    let y = name("#y");
    let ops = vec![
        Op::ClassPrivateField {
            initializer: None,
            is_static: false,
            name: x.clone(),
        },
        Op::ClassPrivateMethod {
            function: 2,
            is_static: true,
            name: y,
        },
        Op::PrivateGet(x.clone()),
        Op::PrivateSet {
            name: x.clone(),
            mode: 0,
        },
        Op::PrivateSet {
            name: x.clone(),
            mode: 1,
        },
        Op::PrivateIn(x.clone()),
        Op::PrivateUpdate { name: x, mode: 0 },
    ];
    let keys: Vec<_> = collect_constants(&ops).unwrap().into_iter().collect();
    let encode_keys = keys
        .iter()
        .enumerate()
        .map(|(i, k)| (k.clone(), i as u32))
        .collect();
    let decode_keys: Vec<_> = keys.iter().map(Vec::as_slice).collect();
    let (wire, offsets) = encode_code(&ops, &encode_keys, PROFILE).unwrap();
    assert_eq!(
        wire,
        [
            0x7f, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0x7e, 2, 0, 0, 0, 1, 2, 0, 0, 0, 0x80, 1, 0, 0, 0,
            0x81, 1, 0, 0, 0, 0, 0x81, 1, 0, 0, 0, 1, 0x82, 1, 0, 0, 0, 0x83, 1, 0, 0, 0, 0,
        ]
    );
    assert_eq!(
        decode_code(&wire, &decode_keys, &mut MAX_BYTES.clone(), PROFILE).unwrap(),
        (ops, offsets)
    );
    assert!(matches!(
        decode_code(
            &wire,
            &decode_keys,
            &mut MAX_BYTES.clone(),
            ScriptProfile::PublicClassElements
        ),
        Err(WireError::Incompatible)
    ));

    for index in [1, 9, 11, 19, 21, 24, 26, 30, 32, 36, 38, 41, 43, 47] {
        assert!(
            matches!(
                decode_code(
                    &wire[..index],
                    &decode_keys,
                    &mut MAX_BYTES.clone(),
                    PROFILE
                ),
                Err(WireError::Format)
            ),
            "truncated instruction at {index}"
        );
    }
    for (at, value) in [(5, 2), (6, 0), (6, 3), (11, 0), (15, 2), (30, 2), (47, 4)] {
        let mut forged = wire.clone();
        forged[at] = value;
        assert!(
            matches!(
                decode_code(&forged, &decode_keys, &mut MAX_BYTES.clone(), PROFILE),
                Err(WireError::Format)
            ),
            "forged byte {at}"
        );
    }
    for invalid in [
        vec![1, 0, 0, 0, 0],
        instructions::text_key(name("#").into_iter()),
        instructions::text_key(name("#1").into_iter()),
        instructions::text_key(name("x").into_iter()),
        instructions::text_key([35, 0xd800].into_iter()),
    ] {
        assert!(matches!(
            decode_code(&wire[20..25], &[&invalid], &mut MAX_BYTES.clone(), PROFILE),
            Err(WireError::Format)
        ));
    }
    let reserved = instructions::text_key(name("#constructor").into_iter());
    assert!(matches!(
        decode_code(&wire[..10], &[&reserved], &mut MAX_BYTES.clone(), PROFILE),
        Err(WireError::Format)
    ));
}

#[test]
fn declaration_ordinals_and_shared_prefixes_follow_discovery() {
    let program = artifact("class C { #f = 1; get #p() { return this.#f; } x; static #s() {} set #p(x) { this.#f = x; } static y; }");
    let opener = program
        .ops()
        .iter()
        .position(|op| matches!(op, Op::ClassBegin { .. }))
        .unwrap();
    let plan = program.class_element_plan(0, opener).unwrap();
    assert_eq!(
        plan.private_declarations
            .iter()
            .map(|decl| String::from_utf16(&decl.name).unwrap())
            .collect::<Vec<_>>(),
        ["#f", "#p", "#s"]
    );
    assert_eq!(plan.instance_fields, [plan.discovery[0], plan.discovery[2]]);
    assert_eq!(plan.static_elements, [plan.discovery[5]]);
    assert_eq!(plan.instance_private_methods, [1]);
    assert_eq!(plan.static_private_methods, [2]);
    assert_eq!(
        plan.private_method_halves,
        [plan.discovery[1], plan.discovery[3], plan.discovery[4]]
    );
    let expected = [0, 0, 1, 1, 2, 3, 3];
    for (progress, expected) in expected.into_iter().enumerate() {
        assert_eq!(
            plan.private_method_prefix(progress).unwrap(),
            &plan.private_method_halves[..expected]
        );
    }
    assert!(plan.private_method_prefix(expected.len()).is_none());
    assert_eq!(
        program.class_private_declaration(0, plan.discovery[4]),
        Some(1)
    );
    assert_eq!(
        program.class_method_owner(0, plan.discovery[4]),
        Some(opener)
    );
    for site in [plan.discovery[0], plan.discovery[1]] {
        let offset = program.class_site_offset(0, site).unwrap();
        assert_eq!(program.class_site_at_offset(0, offset).unwrap().0, site);
    }
}

#[test]
fn private_projection_distinguishes_heritage_materialized_and_empty_scopes() {
    let program = artifact(
        "class Outer {
          #x;
          m(a = (() => this.#x)) {
            let t;
            function hoisted() { return () => this.#x; }
            return class Inner extends (this.#x, Object) {
              #x;
              [this.#x]() {}
              static { let y; (() => this.#x); }
              p = () => this.#x;
            };
          }
        }",
    );
    let mut accesses = Vec::new();
    for (i, function) in program.functions().iter().enumerate() {
        let entry = i as u32 + 1;
        for (pc, op) in function.ops.iter().enumerate() {
            if !matches!(op, Op::PrivateGet(_)) {
                continue;
            }
            let site = program.private_use(entry, pc).unwrap();
            accesses.push((entry, site));
            let mut captures = program.private_captures(entry);
            if site.owner.entry != entry {
                assert!(
                    captures
                        .any(|capture| capture.owner == site.owner
                            && capture.position == site.capture)
                );
                assert_eq!(site.capture, site.frame_slot);
            }
        }
    }
    assert_eq!(accesses.len(), 6);
    let local = accesses
        .iter()
        .find(|(entry, site)| site.owner.entry == *entry)
        .unwrap();
    let inherited_at_heritage = accesses
        .iter()
        .find(|(entry, site)| *entry == local.0 && site.owner.entry == 0)
        .unwrap();
    assert_eq!(inherited_at_heritage.1.capture, 0);
    assert!(local.1.capture > inherited_at_heritage.1.capture);
}

#[test]
fn deferred_access_and_creation_proofs_cover_dead_code() {
    let source = "class C { #x; m() { return; (() => this.#x); } }";
    let program = artifact(source);
    let mut functions = program.functions().to_vec();
    let cursor = functions
        .iter()
        .position(|function| {
            function
                .ops
                .iter()
                .any(|op| matches!(op, Op::PrivateGet(_)))
        })
        .unwrap();
    for op in &mut functions[cursor].ops {
        if let Op::PrivateGet(name) = op {
            *name = "#undeclared".encode_utf16().collect();
        }
    }
    assert!(matches!(
        encode(&with_functions(&program, functions), &[0; 32]),
        Err(WireError::Format)
    ));

    let mut functions = program.functions().to_vec();
    let target = cursor as u32 + 1;
    let creator = functions
        .iter_mut()
        .find(|entry| entry.ops.contains(&Op::MakeFunction(target)))
        .unwrap();
    let insertion = creator.ops.len() - 2;
    creator.ops.splice(
        insertion..insertion,
        [
            Op::EnterScope(vec![Binding {
                name: "lexical".into(),
                mutable: true,
            }]),
            Op::MakeFunction(target),
            Op::Pop,
            Op::LeaveScope,
        ],
    );
    assert!(matches!(
        encode(&with_functions(&program, functions), &[0; 32]),
        Err(WireError::Format)
    ));

    let mut functions = program.functions().to_vec();
    let body = &mut functions[cursor].ops;
    body.splice(
        body.len() - 1..body.len() - 1,
        [Op::MakeFunction(target), Op::Pop],
    );
    assert!(matches!(
        encode(&with_functions(&program, functions), &[0; 32]),
        Err(WireError::Format)
    ));
}

fn with_functions(program: &ScriptProgram, functions: Vec<Function>) -> ScriptProgram {
    replace_bodies(program, program.ops().to_vec(), functions)
}

fn replace_bodies(
    program: &ScriptProgram,
    ops: Vec<Op>,
    functions: Vec<Function>,
) -> ScriptProgram {
    let protection = (0..functions.len() + 1)
        .map(|entry| crate::compiler::Protection {
            regions: program.regions(entry).to_vec(),
            destinations: program.destinations(entry).to_vec(),
            ..Default::default()
        })
        .collect();
    ScriptProgram::from_parts(ops, functions, PROFILE, BTreeMap::new(), protection)
}

#[test]
fn rejects_wrong_private_declaration_kinds_owners_and_synthetic_roles() {
    let program = artifact("class C { #x = 1; static #y; get #p() {} set #p(x) {} #m() {} }");
    let mut fields = Vec::new();
    let mut methods = Vec::new();
    for (site, op) in program.ops().iter().enumerate() {
        match op {
            Op::ClassPrivateField { .. } => fields.push(site),
            Op::ClassPrivateMethod { .. } => methods.push(site),
            _ => {}
        }
    }

    let check = |ops| {
        assert!(matches!(
            encode(
                &replace_bodies(&program, ops, program.functions().to_vec()),
                &[0; 32]
            ),
            Err(WireError::Format)
        ));
    };
    let mut ops = program.ops().to_vec();
    let Op::ClassPrivateField {
        name: duplicate,
        is_static,
        ..
    } = &mut ops[fields[1]]
    else {
        unreachable!()
    };
    *duplicate = name("#x");
    *is_static = false;
    check(ops);

    let mut ops = program.ops().to_vec();
    let Op::ClassPrivateMethod { is_static, .. } = &mut ops[methods[1]] else {
        unreachable!()
    };
    *is_static = true;
    check(ops);

    let mut ops = program.ops().to_vec();
    let Op::ClassPrivateMethod {
        name: duplicate, ..
    } = &mut ops[methods[2]]
    else {
        unreachable!()
    };
    *duplicate = name("#p");
    check(ops);

    let mut ops = program.ops().to_vec();
    let Op::ClassPrivateMethod { function, .. } = ops[methods[2]] else {
        unreachable!()
    };
    let Op::ClassPrivateField { initializer, .. } = &mut ops[fields[0]] else {
        unreachable!()
    };
    *initializer = Some(function);
    check(ops);

    // Move the declaration out of its class interval while retaining its
    // unique member role, so the offender is the owner proof.
    let mut ops = program.ops().to_vec();
    let outside = ops.len() - 2;
    ops.swap(methods[2], outside);
    assert!(matches!(
        encode(
            &replace_bodies(&program, ops, program.functions().to_vec()),
            &[0; 32]
        ),
        Err(WireError::ControlFlow)
    ));
}

#[test]
fn heritage_cannot_select_body_only_names_or_reuse_formed_creators() {
    let program = artifact(
        "class O { #outer; m() {
            return class I extends (this.#outer, 0, Object) {
                #inner; [(() => this.#outer, 'x')]() {}
            };
        } }",
    );
    let entry = program
        .functions()
        .iter()
        .position(|f| {
            f.ops
                .iter()
                .any(|op| matches!(op, Op::DerivedClassHeritage))
        })
        .unwrap();

    let mut functions = program.functions().to_vec();
    let containing = &mut functions[entry].ops;
    let heritage = containing
        .iter()
        .position(|op| *op == Op::DerivedClassHeritage)
        .unwrap();
    let access = containing[..heritage]
        .iter_mut()
        .find(|op| matches!(op, Op::PrivateGet(_)))
        .unwrap();
    *access = Op::PrivateGet(name("#inner"));
    assert!(matches!(
        encode(&with_functions(&program, functions), &[0; 32]),
        Err(WireError::Format)
    ));

    let mut functions = program.functions().to_vec();
    let containing = &mut functions[entry].ops;
    let child = containing[heritage..]
        .iter()
        .find_map(|op| match op {
            Op::MakeFunction(child) => Some(*child),
            _ => None,
        })
        .unwrap();
    let disposable = containing[..heritage]
        .iter_mut()
        .find(|op| **op == Op::Number(0.0))
        .unwrap();
    *disposable = Op::MakeFunction(child);
    // Both edges capture the same physical scope slots. Only the body edge
    // may use the inner class scope as a private owner.
    assert!(matches!(
        encode(&with_functions(&program, functions), &[0; 32]),
        Err(WireError::Format)
    ));
}

#[test]
fn dead_overwritten_hoist_keeps_private_ancestry_for_descendants() {
    let program = artifact(
        "class C {
            #x;
            m() {
                function f() { return () => this.#x; }
                function f() { return 1; }
                return f();
            }
        }",
    );
    let (child, pc) = program
        .functions()
        .iter()
        .enumerate()
        .find_map(|(index, f)| {
            f.ops
                .iter()
                .position(|op| matches!(op, Op::PrivateGet(_)))
                .map(|pc| (index as u32 + 1, pc))
        })
        .unwrap();
    let selected = program.private_use(child, pc).unwrap();
    assert_eq!(selected.owner.entry, 0);
    assert_eq!(selected.capture, 0);
    assert_eq!(
        program.private_captures(child).collect::<Vec<_>>(),
        [PrivateCapture {
            owner: selected.owner,
            position: 0
        }]
    );
    // Exact projection includes the method's parameter scope and the dead
    // declaration's parameter scope. Both body scopes have empty bindings.
    assert_eq!(program.private_capture_count(child), Some(3));
}

#[test]
fn abrupt_block_ends_and_lexical_for_exits_preserve_scope_projections() {
    artifact(
        "function harness(x) {
            switch (x) {
                case 1: return true;
                case 2: if (x) { return false; }
                default: return false;
            }
         }
         function assertions(x) {
            try { if (x) { return 1; } throw 2; }
            catch (e) { if (e) { return 2; } throw e; }
         }
         for (let i = 0; i < 10; i++) {
            class C { #v = i; m() { return this.#v; } }
            if (i) { continue; }
            if (i === 2) { break; }
            new C().m();
         }",
    );
}

#[test]
fn frame_prefix_skips_empty_slots_and_shares_local_links() {
    let program = artifact(
        "{ {
            (class { #x; [(this.#x, this.#x, 'm')]() {} });
        } }
        class Outer {
            #y;
            m() {
                { {
                    return class { #x; [(this.#x, this.#y, 'm')]() {} };
                } }
            }
        }",
    );
    let uses = |entry, ops: &[Op]| {
        ops.iter()
            .enumerate()
            .filter_map(|(pc, _)| program.private_use(entry, pc))
            .collect::<Vec<_>>()
    };
    let script = uses(0, program.ops());
    assert_eq!(script.len(), 2);
    assert_eq!(script[0].local_scope, script[1].local_scope);
    assert_eq!(script[0].frame_slot, 2);
    assert_eq!(script[0].capture, 0);
    assert_eq!(
        program
            .private_frame_scope_slots(0, script[0])
            .collect::<Vec<_>>(),
        [2]
    );

    let (entry, nested) = program
        .functions()
        .iter()
        .enumerate()
        .find_map(|(index, function)| {
            let entry = index as u32 + 1;
            let nested = uses(entry, &function.ops);
            (!nested.is_empty()).then_some((entry, nested))
        })
        .unwrap();
    assert_eq!(nested.len(), 2);
    assert_eq!(nested[0].frame_slot, 5);
    assert_eq!(nested[0].capture, 2);
    assert_eq!(
        program
            .private_frame_scope_slots(entry, nested[0])
            .collect::<Vec<_>>(),
        [5, 1, 0]
    );
    assert_eq!(
        program
            .private_frame_scope_slots(entry, nested[1])
            .collect::<Vec<_>>(),
        [0]
    );
}
