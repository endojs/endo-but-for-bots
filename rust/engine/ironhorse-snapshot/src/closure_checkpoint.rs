//! Read-only executable and concrete capture binding for a provisional
//! standalone restart. The caller owns the trusted publication transaction.

use crate::SnapshotError;
use ironhorse_vm::aot::{AuthorizedRootedScript, ClosureEntry};
use ironhorse_vm::{Interp, Kind, Payload, Slot, SlotIndex};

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
    let corrupt = SnapshotError::Corrupt;
    let artifact = authorized.verified();
    let (code, bodies) = machine.standalone_body_bindings(4096).ok_or_else(|| {
        corrupt("expected quiescent standalone callables in one retained segment")
    })?;
    let names = machine.program_symbol_names();
    let slots = machine.slots();
    let live = |index: SlotIndex| {
        (index.0 < slots.capacity() && !slots.is_free_index(index)).then(|| slots.get(index))
    };
    let linked = artifact
        .restore_linked(names)
        .map_err(|_| corrupt("closure restart symbol relocation failed"))?;
    if linked != code {
        return Err(corrupt("linked cache differs from the verified artifact"));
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
            .ok_or_else(|| corrupt("callable does not name a verified entry"))?;
        let owner = live(body.owner).ok_or_else(|| corrupt("callable owner is not live"))?;
        let arity = u32::from(linked[entry.start as usize + 1]);
        if owner.kind != Kind::Instance || body.arity != arity || !body.home.is_null() {
            return Err(corrupt("callable has incompatible runtime metadata"));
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
    let corrupt = SnapshotError::Corrupt;
    let environment = live(environment)
        .filter(|slot| {
            slot.kind == Kind::Instance && slot.value == Payload::Reference(SlotIndex::NULL)
        })
        .ok_or_else(|| corrupt("callable has no live closure environment"))?;
    let behavior = live(environment.next)
        .filter(|slot| slot.kind == Kind::Uninitialized && slot.value == Payload::None)
        .ok_or_else(|| corrupt("closure environment has no behavior slot"))?;
    let mut next = behavior.next;
    let mut cells = Vec::with_capacity(count);
    for _ in 0..count {
        let capture = live(next).ok_or_else(|| corrupt("capture slot is not live"))?;
        let (Kind::Closure, Payload::Reference(cell)) = (capture.kind, capture.value) else {
            return Err(corrupt("capture is not a cell reference"));
        };
        if capture.flag != 0
            || !live(cell).is_some_and(|slot| slot.flag == 0 && slot.id == 0 && slot.next.is_null())
        {
            return Err(corrupt("capture does not refer to a live mutable cell"));
        }
        next = capture.next;
        cells.push(cell);
    }
    if !next.is_null() {
        return Err(corrupt("capture list exceeds the verified entry layout"));
    }
    Ok(cells)
}
