//! Verify private class entry protocols and materialize authenticated class plans.

use std::collections::BTreeMap;

use crate::compiler::{
    ClassElementIndexes, ClassElementPlan, ClassElementSite, ClassName, MethodKind,
    PrivateDeclaration,
};

use super::{ClassRole, Op, ScriptProfile, ScriptProgram, WireError};

pub(super) fn role_word(role: Option<ClassRole>) -> u16 {
    match role {
        Some(ClassRole::FieldInitializer) => 1,
        Some(ClassRole::StaticBlock) => 2,
        _ => 0,
    }
}

pub(super) fn is_private(role: Option<ClassRole>) -> bool {
    role_word(role) != 0
}

pub(super) fn decode_role(
    profile: ScriptProfile,
    entry: usize,
    word: u16,
    flags: u16,
    name: u32,
    arity: usize,
) -> Result<Option<ClassRole>, WireError> {
    if word == 0 {
        return Ok(None);
    }
    if !profile.supports_public_class_elements()
        || entry == 0
        || flags != 0
        || name != 0
        || arity != 0
    {
        return Err(WireError::Format);
    }
    match word {
        1 => Ok(Some(ClassRole::FieldInitializer)),
        2 => Ok(Some(ClassRole::StaticBlock)),
        _ => Err(WireError::Format),
    }
}

pub(super) fn verify_body(
    program: &ScriptProgram,
    entry: usize,
    role: Option<ClassRole>,
    ops: &[Op],
) -> Result<(), WireError> {
    let mut namers = ops.iter().filter(|op| {
        matches!(
            op,
            Op::ClassFieldMakeNamed(_)
                | Op::ClassBegin {
                    name: ClassName::FieldKey,
                    ..
                }
                | Op::DerivedClassBegin {
                    name: ClassName::FieldKey,
                    ..
                }
        )
    });
    if namers.next().is_some()
        && (role != Some(ClassRole::FieldInitializer) || namers.next().is_some())
    {
        return Err(WireError::Format);
    }
    if !is_private(role) {
        return Ok(());
    }
    let Some((Op::ReturnFunction, body)) = ops.split_last() else {
        return Err(WireError::ControlFlow);
    };
    if body.iter().any(|op| {
        matches!(
            op,
            Op::ReturnFunction
                | Op::Await
                | Op::Yield
                | Op::YieldDelegate
                | Op::SuperCall(_)
                | Op::SuperCallBegin { .. }
        )
    }) {
        return Err(WireError::ControlFlow);
    }

    if role == Some(ClassRole::FieldInitializer) {
        if !matches!(body.first(), Some(Op::InstantiateBody(bindings, hoisted, vars))
            if bindings.is_empty() && hoisted.is_empty() && vars.is_empty())
        {
            return Err(WireError::ControlFlow);
        }
    } else {
        // The normal edge after Undefined exclusively supplies the return value.
        // Other protected transfers target their own explicit entry instructions.
        if !matches!(body.first(), Some(Op::InstantiateBody(..)))
            || body.last() != Some(&Op::Undefined) || body.iter().any(|op| {
            matches!(op,
                Op::Jump(to) | Op::JumpIfFalse(to) | Op::JumpIfTrue(to) | Op::JumpIfNotNullish(to)
                | Op::LogicalMemberBranch { target: to, .. }
                    if *to as usize == body.len()
            )
        })
            || program
                .regions(entry)
                .iter()
                .any(|region| region.end == body.len())
        {
            return Err(WireError::ControlFlow);
        }
    }
    Ok(())
}

pub(super) fn index(program: &ScriptProgram) -> Result<ClassElementIndexes, WireError> {
    if !program.profile().supports_public_class_elements() {
        return Ok(ClassElementIndexes::default());
    }
    let entries = program.functions().len() + 1;
    let mut indexes = ClassElementIndexes {
        private_sites: vec![None; entries],
        arrow_homes: vec![None; entries],
        synthetic_new_targets: vec![false; entries],
        ..ClassElementIndexes::default()
    };
    let mut children = vec![Vec::new(); entries];
    let mut creation_count = vec![0usize; entries];

    // Each record below accounts for a decoded instruction or an opener.
    // The decoder has already applied the entry and total instruction bounds.
    for (entry, ops) in std::iter::once(program.ops())
        .chain(program.functions().iter().map(|entry| entry.ops.as_slice()))
        .enumerate()
    {
        let owner = entry as u32;
        let mut openers = Vec::new();
        let mut private_names = Vec::new();
        for (pc, op) in ops.iter().enumerate() {
            match op {
                Op::ClassBegin { .. } | Op::DerivedClassBegin { .. } => {
                    openers.push(pc);
                    private_names.push(BTreeMap::<&[u16], u32>::new());
                    indexes.plans.insert(
                        (owner, pc),
                        ClassElementPlan {
                            computed_prefix_lengths: vec![0],
                            private_method_prefix_lengths: if program
                                .profile()
                                .supports_private_class_elements()
                            {
                                vec![0]
                            } else {
                                Vec::new()
                            },
                            ..ClassElementPlan::default()
                        },
                    );
                }
                Op::ClassEnd => {
                    openers.pop().ok_or(WireError::ControlFlow)?;
                    private_names.pop();
                }
                Op::ClassField { .. }
                | Op::ClassStaticBlock(_)
                | Op::ClassMethod { .. }
                | Op::ClassPrivateField { .. }
                | Op::ClassPrivateMethod { .. } => {
                    let opener = *openers.last().ok_or(WireError::ControlFlow)?;
                    let plan = indexes
                        .plans
                        .get_mut(&(owner, opener))
                        .ok_or(WireError::ControlFlow)?;
                    indexes.owners.insert((owner, pc), opener);
                    let (name, kind, static_flag) = match op {
                        Op::ClassPrivateField {
                            name, is_static, ..
                        } => (Some(name.as_slice()), None, *is_static),
                        Op::ClassPrivateMethod {
                            name,
                            is_static,
                            function,
                        } => (
                            Some(name.as_slice()),
                            Some(
                                program.functions()[*function as usize - 1]
                                    .method
                                    .ok_or(WireError::Format)?,
                            ),
                            *is_static,
                        ),
                        _ => (None, None, false),
                    };
                    if let Some(name) = name {
                        let names = private_names.last_mut().ok_or(WireError::ControlFlow)?;
                        let ordinal =
                            index_private_declaration(plan, names, name, kind, static_flag, pc)?;
                        indexes
                            .private_declaration_sites
                            .insert((owner, pc), ordinal);
                    }
                    let (private_entry, is_static) = match op {
                        Op::ClassField {
                            initializer,
                            is_static,
                            key,
                        } => {
                            if *is_static {
                                plan.static_elements.push(pc);
                            } else {
                                plan.instance_fields.push(pc);
                            }
                            if key.is_none() {
                                plan.computed_fields.push(pc);
                                if *is_static {
                                    plan.computed_static_fields.push(pc);
                                }
                            }
                            (*initializer, *is_static)
                        }
                        Op::ClassPrivateField {
                            initializer,
                            is_static,
                            ..
                        } => {
                            if *is_static {
                                plan.static_elements.push(pc);
                            } else {
                                plan.instance_fields.push(pc);
                            }
                            (*initializer, *is_static)
                        }
                        Op::ClassStaticBlock(entry) => {
                            plan.static_elements.push(pc);
                            (Some(*entry), true)
                        }
                        _ => (None, false),
                    };
                    plan.discovery.push(pc);
                    plan.computed_prefix_lengths
                        .push(plan.computed_fields.len());
                    if program.profile().supports_private_class_elements() {
                        plan.private_method_prefix_lengths
                            .push(plan.private_method_halves.len());
                    }
                    if let Some(entry) = private_entry {
                        indexes.private_sites[entry as usize] = Some(ClassElementSite {
                            owner,
                            opener,
                            site: pc,
                            is_static,
                        });
                    }
                }
                Op::MakeFunction(child)
                | Op::ObjectLiteralMakeNamed(child)
                | Op::ClassFieldMakeNamed(child) => {
                    let id = *child as usize;
                    let target = &program.functions()[id - 1];
                    if target.is_arrow {
                        creation_count[id] += 1;
                        if target.inherits_home || target.captures_new_target {
                            children[entry].push(id);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    for (entry, site) in indexes.private_sites.iter().copied().enumerate() {
        let Some(site) = site else { continue };
        let mut work = vec![(entry, true, true)];
        while let Some((owner, home, new_target)) = work.pop() {
            for &id in &children[owner] {
                let arrow = &program.functions()[id - 1];
                let inherits_home = home && arrow.inherits_home;
                let inherits_new_target = new_target && arrow.captures_new_target;
                if inherits_home
                    && (creation_count[id] != 1 || indexes.arrow_homes[id].replace(site).is_some())
                {
                    return Err(WireError::Format);
                }
                if inherits_new_target {
                    indexes.synthetic_new_targets[id] = true;
                }
                if inherits_home || inherits_new_target {
                    work.push((id, inherits_home, inherits_new_target));
                }
            }
        }
    }
    Ok(indexes)
}

fn index_private_declaration<'a>(
    plan: &mut ClassElementPlan,
    names: &mut BTreeMap<&'a [u16], u32>,
    name: &'a [u16],
    kind: Option<MethodKind>,
    is_static: bool,
    pc: usize,
) -> Result<u32, WireError> {
    use std::collections::btree_map::Entry;

    let ordinal = match names.entry(name) {
        Entry::Vacant(slot) => {
            let ordinal =
                u32::try_from(plan.private_declarations.len()).map_err(|_| WireError::Bounds)?;
            slot.insert(ordinal);
            plan.private_declarations.push(PrivateDeclaration {
                name: name.to_vec(),
                is_static,
                field: None,
                method: None,
                getter: None,
                setter: None,
            });
            if kind.is_some() {
                if is_static {
                    plan.static_private_methods.push(ordinal);
                } else {
                    plan.instance_private_methods.push(ordinal);
                }
            }
            ordinal
        }
        Entry::Occupied(slot) => {
            let existing = &plan.private_declarations[*slot.get() as usize];
            if existing.is_static != is_static
                || existing.field.is_some()
                || existing.method.is_some()
                || !matches!(kind, Some(MethodKind::Getter | MethodKind::Setter))
            {
                return Err(WireError::Format);
            }
            *slot.get()
        }
    };
    let declaration = &mut plan.private_declarations[ordinal as usize];
    let slot = match kind {
        None => &mut declaration.field,
        Some(MethodKind::Ordinary) => &mut declaration.method,
        Some(MethodKind::Getter) => &mut declaration.getter,
        Some(MethodKind::Setter) => &mut declaration.setter,
    };
    if slot.replace(pc).is_some() {
        return Err(WireError::Format);
    }
    if kind.is_some() {
        plan.private_method_halves.push(pc);
    }
    Ok(ordinal)
}
