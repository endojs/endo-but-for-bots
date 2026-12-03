//! Verify lexical receiver capture from every arrow creation, including dead code.

use super::{ClassRole, DerivedArrowSite, Op, ScriptProgram, WireError};

pub(super) fn verify_derived_arrows(
    program: &ScriptProgram,
) -> Result<Vec<Option<DerivedArrowSite>>, WireError> {
    let functions = program.functions();
    if !program.profile().supports_derived_classes() {
        return if functions
            .iter()
            .any(|entry| entry.captures_derived_receiver)
        {
            Err(WireError::Incompatible)
        } else {
            Ok(Vec::new())
        };
    }

    let size = functions.len() + 1;
    let mut creation = vec![None; size];
    let mut children = vec![Vec::new(); size];
    let mut uses_receiver = vec![false; size];
    let mut needs_derived = vec![false; size];
    let mut derived = vec![false; size];
    let mut sites: Vec<Option<DerivedArrowSite>> = vec![None; size];
    let mut work = Vec::new();

    for (owner, ops) in std::iter::once(program.ops())
        .chain(functions.iter().map(|entry| entry.ops.as_slice()))
        .enumerate()
    {
        if owner > 0
            && functions[owner - 1].class_role == Some(ClassRole::ExplicitDerivedConstructor)
        {
            derived[owner] = true;
            work.push(owner);
        }

        for (pc, op) in ops.iter().enumerate() {
            match op {
                Op::This | Op::SuperReference(_) => uses_receiver[owner] = true,
                Op::SuperCallBegin { .. } | Op::SuperReceiverBegin { .. } => {
                    uses_receiver[owner] = true;
                    needs_derived[owner] = true;
                }
                Op::MakeFunction(id)
                | Op::ObjectLiteralMakeNamed(id)
                | Op::ClassFieldMakeNamed(id) => {
                    let child = *id as usize;
                    let entry = child
                        .checked_sub(1)
                        .and_then(|index| functions.get(index))
                        .ok_or(WireError::Format)?;
                    if entry.is_arrow {
                        children[owner].push(child);
                    }
                    if entry.captures_derived_receiver {
                        if !entry.is_arrow
                            || entry.is_generator
                            || creation[child].replace((owner, pc)).is_some()
                        {
                            return Err(WireError::Format);
                        }
                        needs_derived[owner] = true;
                    }
                }
                _ => {}
            }
        }
    }

    // Track even unflagged arrows. An unflagged This in a derived lexical
    // context would otherwise silently read the legacy scalar receiver.
    while let Some(owner) = work.pop() {
        for &child in &children[owner] {
            if derived[child] {
                continue;
            }
            derived[child] = true;
            if functions[child - 1].captures_derived_receiver {
                let (exact_owner, op_index) = creation[child].ok_or(WireError::Format)?;
                if exact_owner != owner {
                    return Err(WireError::Format);
                }
                let constructor = if functions[owner - 1].is_arrow {
                    sites[owner].ok_or(WireError::Format)?.constructor
                } else {
                    owner as u32
                };
                sites[child] = Some(DerivedArrowSite {
                    owner: owner as u32,
                    op_index,
                    constructor,
                });
            }
            work.push(child);
        }
    }

    if needs_derived[0] {
        return Err(WireError::Format);
    }
    for (index, entry) in functions.iter().enumerate() {
        let id = index + 1;
        let required = derived[id] && entry.is_arrow && (needs_derived[id] || uses_receiver[id]);
        if needs_derived[id] && !derived[id]
            || entry.captures_derived_receiver != required
            || entry.captures_derived_receiver && sites[id].is_none()
        {
            return Err(WireError::Format);
        }
    }
    Ok(sites)
}
