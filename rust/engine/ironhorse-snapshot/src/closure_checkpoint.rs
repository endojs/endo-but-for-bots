//! Read-only executable and concrete capture binding for a provisional
//! native restart. The caller owns the trusted publication transaction.

use crate::SnapshotError;
use ironhorse_vm::aot::{AuthorizedRootedScript, ClosureEntry, VerifiedRootedScript};
use ironhorse_vm::{Interp, Kind, Payload, Slot, SlotIndex, StandaloneBodyBinding};

/// The coordinates and verified layout of one retained, ordinary guest callable.
pub struct CallableBinding<'a> {
    pub owner: u32,
    pub environment: u32,
    pub home: u32,
    pub entry: ClosureEntry<'a>,
    pub cells: Vec<SlotIndex>,
}

/// Restore-specific input extents, separate from verification and guest fuel.
#[derive(Debug, Clone, Copy)]
pub struct BindingWork {
    pub retained_bytes: usize,
    pub restored_names: usize,
    pub function_rows: usize,
    pub capture_edges: usize,
}

/// Require the rooted profile's one retained segment and return its verified
/// owner, body and environment bindings. The machine remains provisional until
/// the caller compares these coordinates to its published graph.
pub fn collect_rooted_callables<'wire>(
    machine: &Interp,
    authorized: &AuthorizedRootedScript<'_, 'wire>,
) -> Result<(Vec<CallableBinding<'wire>>, BindingWork), SnapshotError> {
    let (code, bodies) = machine.standalone_body_bindings(4096).ok_or_else(|| {
        SnapshotError::Corrupt("expected quiescent standalone callables in one retained segment")
    })?;
    collect_callables(machine, authorized.verified(), code, bodies)
}

/// Require the child trial's single retained segment and the effective
/// global environment of the persistent child instance for every callable.
pub fn collect_child_callables<'wire>(
    machine: &Interp,
    artifact: &VerifiedRootedScript<'wire>,
    owner: SlotIndex,
    identity: u32,
) -> Result<(Vec<CallableBinding<'wire>>, BindingWork), SnapshotError> {
    let (code, bodies) = machine
        .native_child_body_bindings(owner, identity, 4096)
        .ok_or(SnapshotError::Corrupt(
            "expected quiescent callables in the mapped child environment",
        ))?;
    collect_callables(machine, artifact, code, bodies)
}

fn collect_callables<'wire>(
    machine: &Interp,
    artifact: &VerifiedRootedScript<'wire>,
    code: &[u8],
    bodies: Vec<StandaloneBodyBinding>,
) -> Result<(Vec<CallableBinding<'wire>>, BindingWork), SnapshotError> {
    let names = machine.program_symbol_names();
    let slots = machine.slots();
    let live = |index: SlotIndex| {
        (index.0 < slots.capacity() && !slots.is_free_index(index)).then(|| slots.get(index))
    };
    let linked = artifact
        .restore_linked(names)
        .map_err(|_| SnapshotError::Corrupt("closure restart symbol relocation failed"))?;
    if linked != code {
        return Err(SnapshotError::Corrupt(
            "linked cache differs from the verified artifact",
        ));
    }
    let mut rows = Vec::with_capacity(bodies.len());
    let mut work = BindingWork {
        retained_bytes: code.len(),
        restored_names: names.len(),
        function_rows: bodies.len(),
        capture_edges: 0,
    };
    for body in bodies {
        let entry = artifact
            .entry_for_body(body.start as u64, body.length as u64)
            .ok_or_else(|| SnapshotError::Corrupt("callable does not name a verified entry"))?;
        let owner =
            live(body.owner).ok_or_else(|| SnapshotError::Corrupt("callable owner is not live"))?;
        let arity = u32::from(linked[entry.start as usize + 1]);
        if owner.kind != Kind::Instance || body.arity != arity || !body.home.is_null() {
            return Err(SnapshotError::Corrupt(
                "callable has incompatible runtime metadata",
            ));
        }
        let cells = capture_cells(body.environment, entry.captures().len(), live)?;
        work.capture_edges += cells.len();
        rows.push(CallableBinding {
            owner: body.owner.0,
            environment: body.environment.0,
            home: body.home.0,
            entry,
            cells,
        });
    }
    Ok((rows, work))
}

fn capture_cells(
    environment: SlotIndex,
    count: usize,
    live: impl Fn(SlotIndex) -> Option<Slot>,
) -> Result<Vec<SlotIndex>, SnapshotError> {
    let environment = live(environment)
        .filter(|slot| {
            slot.kind == Kind::Instance && slot.value == Payload::Reference(SlotIndex::NULL)
        })
        .ok_or_else(|| SnapshotError::Corrupt("callable has no live closure environment"))?;
    let behavior = live(environment.next)
        .filter(|slot| slot.kind == Kind::Uninitialized && slot.value == Payload::None)
        .ok_or_else(|| SnapshotError::Corrupt("closure environment has no behavior slot"))?;
    let mut next = behavior.next;
    let mut cells = Vec::with_capacity(count);
    for _ in 0..count {
        let capture =
            live(next).ok_or_else(|| SnapshotError::Corrupt("capture slot is not live"))?;
        let (Kind::Closure, Payload::Reference(cell)) = (capture.kind, capture.value) else {
            return Err(SnapshotError::Corrupt("capture is not a cell reference"));
        };
        if capture.flag != 0
            || !live(cell).is_some_and(|slot| slot.flag == 0 && slot.id == 0 && slot.next.is_null())
        {
            return Err(SnapshotError::Corrupt(
                "capture does not refer to a live mutable cell",
            ));
        }
        next = capture.next;
        cells.push(cell);
    }
    if !next.is_null() {
        return Err(SnapshotError::Corrupt(
            "capture list exceeds the verified entry layout",
        ));
    }
    Ok(cells)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ironhorse_compile::{aot_producer::envelope, compile_atoms_goal, Goal};
    use ironhorse_vm::{
        aot::{
            compiled_rooted_metadata, rooted_source_digest, SourceBinding, ROOTED_PROFILE,
            TRUSTED_SCRIPT_CONTEXT,
        },
        parse_symbols_checked,
    };

    #[test]
    fn callable_binding_checks_before_using_retained_code() {
        let source = include_str!(
            "../../targets/native/fixtures/native-aot-closure-restart/ordinary-seed.js"
        );
        let (code, symbols) = compile_atoms_goal(source, Goal::Script, true).unwrap();
        let atoms = parse_symbols_checked(&symbols).unwrap();
        let source: Vec<_> = source.encode_utf16().collect();
        let metadata = compiled_rooted_metadata(&code, &symbols).unwrap();
        let wire = envelope(
            ROOTED_PROFILE,
            rooted_source_digest(&source).unwrap(),
            &code,
            &symbols,
            &metadata,
        );
        let artifact = VerifiedRootedScript::verify(&wire).unwrap();
        let binding = SourceBinding {
            artifact_id: *artifact.artifact_id(),
            context: TRUSTED_SCRIPT_CONTEXT,
            entry: 0,
            source: &source,
        };
        let authorized = artifact.authorize_root(&binding, &source).unwrap();
        let mut vm = Interp::new();
        assert!(matches!(
            collect_rooted_callables(&vm, &authorized),
            Err(SnapshotError::Corrupt(
                "expected quiescent standalone callables in one retained segment"
            ))
        ));
        let root = vm.standalone_snapshot_global().unwrap();
        assert!(matches!(
            collect_child_callables(&vm, &artifact, root, 1),
            Err(SnapshotError::Corrupt(
                "expected quiescent callables in the mapped child environment"
            ))
        ));
        assert!(matches!(
            collect_callables(&vm, &artifact, &[], Vec::new()),
            Err(SnapshotError::Corrupt(
                "closure restart symbol relocation failed"
            ))
        ));
        vm.link_intrinsics(&atoms);
        let linked = artifact.restore_linked(vm.program_symbol_names()).unwrap();
        assert!(matches!(
            collect_callables(&vm, &artifact, &[], Vec::new()),
            Err(SnapshotError::Corrupt(
                "linked cache differs from the verified artifact"
            ))
        ));
        let entry = artifact.entry(1).unwrap();
        let mut body = StandaloneBodyBinding {
            owner: SlotIndex::NULL,
            environment: SlotIndex::NULL,
            home: SlotIndex::NULL,
            start: 0,
            length: 0,
            arity: 0,
        };
        assert!(matches!(
            collect_callables(&vm, &artifact, &linked, vec![body]),
            Err(SnapshotError::Corrupt(
                "callable does not name a verified entry"
            ))
        ));
        body.start = entry.start as usize;
        body.length = (entry.end - entry.start) as usize;
        body.arity = u32::from(linked[body.start + 1]);
        assert!(matches!(
            collect_callables(&vm, &artifact, &linked, vec![body]),
            Err(SnapshotError::Corrupt("callable owner is not live"))
        ));
        body.owner = root;
        body.home = root;
        assert!(matches!(
            collect_callables(&vm, &artifact, &linked, vec![body]),
            Err(SnapshotError::Corrupt(
                "callable has incompatible runtime metadata"
            ))
        ));
    }

    #[test]
    fn capture_list_requires_its_exact_live_mutable_layout() {
        let environment = SlotIndex(0);
        let behavior = SlotIndex(1);
        let capture = SlotIndex(2);
        let cell = SlotIndex(3);
        let mut slots = [
            Slot::instance(SlotIndex::NULL),
            Slot::of(Kind::Uninitialized, Payload::None),
            Slot::of(Kind::Closure, Payload::Reference(cell)),
            Slot::integer(7),
        ];
        slots[0].next = behavior;
        slots[1].next = capture;
        let inspect = |environment, count, slots: &[Slot]| {
            capture_cells(environment, count, |index| {
                slots.get(index.0 as usize).copied()
            })
        };
        assert_eq!(inspect(environment, 1, &slots).unwrap(), vec![cell]);
        assert!(matches!(
            inspect(SlotIndex::NULL, 1, &slots),
            Err(SnapshotError::Corrupt(
                "callable has no live closure environment"
            ))
        ));
        assert!(matches!(
            inspect(environment, 1, &slots[..1]),
            Err(SnapshotError::Corrupt(
                "closure environment has no behavior slot"
            ))
        ));
        assert!(matches!(
            inspect(environment, 1, &slots[..2]),
            Err(SnapshotError::Corrupt("capture slot is not live"))
        ));
        assert!(matches!(
            inspect(environment, 1, &slots[..3]),
            Err(SnapshotError::Corrupt(
                "capture does not refer to a live mutable cell"
            ))
        ));
        assert!(matches!(
            inspect(environment, 0, &slots),
            Err(SnapshotError::Corrupt(
                "capture list exceeds the verified entry layout"
            ))
        ));
        slots[2] = Slot::integer(0);
        assert!(matches!(
            inspect(environment, 1, &slots),
            Err(SnapshotError::Corrupt("capture is not a cell reference"))
        ));
    }
}
