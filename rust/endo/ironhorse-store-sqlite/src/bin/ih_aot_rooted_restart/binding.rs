//! The application-specific root and capture topology for the C2 trial.

use ironhorse_snapshot::closure_checkpoint::{collect_rooted_callables, CallableBinding};
use ironhorse_snapshot::SnapshotError;
use ironhorse_vm::aot::{AuthorizedRootedScript, CaptureSource};
use ironhorse_vm::{Interp, Kind, Payload, Slot, SlotIndex};
use std::collections::HashSet;

fn encode_records(bytes: &mut Vec<u8>, rows: &[CallableBinding<'_>]) {
    bytes.extend_from_slice(&(rows.len() as u32).to_be_bytes());
    for row in rows {
        bytes.extend_from_slice(&row.owner.to_be_bytes());
        bytes.extend_from_slice(&row.entry.index.to_be_bytes());
        bytes.extend_from_slice(&row.environment.to_be_bytes());
        bytes.extend_from_slice(&row.home.to_be_bytes());
        let captures = u16::try_from(row.cells.len()).expect("verified capture count");
        bytes.extend_from_slice(&captures.to_be_bytes());
        for cell in &row.cells {
            bytes.extend_from_slice(&cell.0.to_be_bytes());
        }
    }
}

struct FixtureBinding<'wire> {
    artifact: [u8; 32],
    edges: [SlotIndex; 8],
    home: f64,
    rows: Vec<CallableBinding<'wire>>,
}

impl FixtureBinding<'_> {
    fn encode(&self) -> Vec<u8> {
        let mut bytes = b"IHR1".to_vec();
        bytes.extend_from_slice(&self.artifact);
        for index in self.edges {
            bytes.extend_from_slice(&index.0.to_be_bytes());
        }
        bytes.extend_from_slice(&self.home.to_bits().to_be_bytes());
        encode_records(&mut bytes, &self.rows);
        bytes
    }
}

fn collect_fixture<'wire>(
    machine: &Interp,
    authorized: &AuthorizedRootedScript<'_, 'wire>,
) -> Result<FixtureBinding<'wire>, SnapshotError> {
    let corrupt = SnapshotError::Corrupt;
    let root = machine
        .standalone_snapshot_global()
        .ok_or_else(|| corrupt("closure restart has no standalone root"))?;
    let artifact = authorized.verified();
    let (rows, work) = collect_rooted_callables(machine, authorized)?;
    println!("rooted binding work {work:?}");

    let edge = |owner, name| match machine.snapshot_own_data_property(owner, name) {
        Some(Slot {
            kind: Kind::Reference,
            value: Payload::Reference(index),
            ..
        }) => Ok(index),
        _ => Err(corrupt(
            "rooted closure property is not an own data reference",
        )),
    };
    let first = edge(root, "restartFirst")?;
    let second = edge(root, "restartSecond")?;
    let alias = edge(root, "restartAlias")?;
    let first_bump = edge(first, "bump")?;
    let first_read = edge(first, "read")?;
    let second_bump = edge(second, "bump")?;
    let second_read = edge(second, "read")?;
    if first == second || alias != first_bump {
        return Err(corrupt(
            "rooted closure alias or activation identity differs",
        ));
    }
    let roots = [first_bump, first_read, second_bump, second_read];
    if roots.into_iter().collect::<HashSet<_>>().len() != roots.len() {
        return Err(corrupt("rooted closure callables must be distinct"));
    }
    let lookup = |owner: SlotIndex| {
        rows.iter()
            .find(|row| row.owner == owner.0)
            .ok_or_else(|| corrupt("rooted owner is not a verified callable"))
    };
    let a_bump = lookup(first_bump)?;
    let a_read = lookup(first_read)?;
    let b_bump = lookup(second_bump)?;
    let b_read = lookup(second_read)?;
    if a_bump.entry.index == a_read.entry.index
        || a_bump.entry.index != b_bump.entry.index
        || a_read.entry.index != b_read.entry.index
        || a_bump.entry.parent != a_read.entry.parent
        || a_bump.cells.len() != 1
        || b_bump.cells.len() != 1
        || a_bump.cells != a_read.cells
        || b_bump.cells != b_read.cells
        || a_bump.cells == b_bump.cells
        || a_bump.entry.captures().ne(a_read.entry.captures())
        || !a_bump
            .entry
            .captures()
            .all(|capture| matches!(capture.source, CaptureSource::Local(_)))
    {
        return Err(corrupt(
            "rooted closures have an incompatible capture topology",
        ));
    }
    let home = match machine.snapshot_own_data_property(root, "restartHome") {
        Some(Slot {
            kind: Kind::Integer,
            value: Payload::Integer(value),
            ..
        }) => f64::from(value),
        Some(Slot {
            kind: Kind::Number,
            value: Payload::Number(value),
            ..
        }) => value,
        _ => return Err(corrupt("rooted closure home marker is not an own Number")),
    };
    Ok(FixtureBinding {
        artifact: *artifact.artifact_id(),
        edges: [
            root,
            first,
            second,
            alias,
            first_bump,
            first_read,
            second_bump,
            second_read,
        ],
        home,
        rows,
    })
}

/// Collect the callable and capture binding committed with the store transaction.
pub(super) fn capture_rooted_bindings(
    machine: &Interp,
    authorized: &AuthorizedRootedScript<'_, '_>,
) -> Result<Vec<u8>, SnapshotError> {
    collect_fixture(machine, authorized).map(|binding| binding.encode())
}

/// Check an authoritative transaction's binding before using a provisional
/// restored machine for the next delivery.
pub(super) fn validate_rooted_bindings(
    machine: &Interp,
    authorized: &AuthorizedRootedScript<'_, '_>,
    expected: &[u8],
) -> Result<(), SnapshotError> {
    if capture_rooted_bindings(machine, authorized)? != expected {
        return Err(SnapshotError::Corrupt(
            "saved rooted callable binding differs from the restored graph",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ironhorse_compile::aot_producer::envelope;
    use ironhorse_compile::{compile_atoms_goal, Goal};
    use ironhorse_snapshot::{from_snapshot_bytes, MachineSnapshot, Signature};
    use ironhorse_vm::aot::{
        compiled_rooted_metadata, rooted_source_digest, SourceBinding, VerifiedRootedScript,
        ROOTED_PROFILE, TRUSTED_SCRIPT_CONTEXT,
    };
    use ironhorse_vm::{parse_symbols_checked, DeliveryCompletion};

    const SEED: &str = include_str!(
        "../../../../../engine/targets/native/fixtures/native-aot-closure-restart/ordinary-seed.js"
    );

    fn script(source: &str) -> (Vec<u8>, Vec<u8>) {
        compile_atoms_goal(source, Goal::Script, true).unwrap()
    }

    fn linked_run(machine: &mut Interp, source: &str) {
        let (code, symbols) = script(source);
        let symbols = parse_symbols_checked(&symbols).unwrap();
        let code = machine.relink_native_delivery(&code, &symbols).unwrap();
        assert!(machine.run_bounded(&code, 250_000).completed);
    }

    #[test]
    fn typed_bindings_refuse_wrong_entry_activation_and_root_alias() {
        let mut machine = Interp::new();
        linked_run(&mut machine, "lockdown();");
        machine.install_native_delivery_emit(7).unwrap();

        let (code, symbols) = script(SEED);
        let source: Vec<u16> = SEED.encode_utf16().collect();
        let metadata = compiled_rooted_metadata(&code, &symbols).unwrap();
        let wire = envelope(
            ROOTED_PROFILE,
            rooted_source_digest(&source).unwrap(),
            &code,
            &symbols,
            &metadata,
        );
        let artifact = VerifiedRootedScript::verify(&wire).unwrap();
        let source_binding = SourceBinding {
            artifact_id: *artifact.artifact_id(),
            context: TRUSTED_SCRIPT_CONTEXT,
            entry: 0,
            source: &source,
        };
        let authorized = artifact.authorize_root(&source_binding, &source).unwrap();
        let outcome = authorized
            .run_delivery(&mut machine, super::super::limits(10_000))
            .unwrap();
        assert_eq!(outcome.completion, DeliveryCompletion::Return);

        let signature = Signature::new("C2 typed correspondence");
        let checkpoint = machine.write_snapshot(&signature).unwrap();
        let reopen = || from_snapshot_bytes(&checkpoint, &signature).unwrap();
        let published = capture_rooted_bindings(&machine, &authorized).unwrap();
        let mut graph = collect_fixture(&machine, &authorized).unwrap();

        let position = |rows: &[CallableBinding<'_>], owner: SlotIndex| {
            rows.iter().position(|row| row.owner == owner.0).unwrap()
        };
        let first_bump = position(&graph.rows, graph.edges[4]);
        let first_read = position(&graph.rows, graph.edges[5]);
        let second_bump = position(&graph.rows, graph.edges[6]);
        let second_read = position(&graph.rows, graph.edges[7]);

        let entry = graph.rows[first_bump].entry;
        graph.rows[first_bump].entry = graph.rows[first_read].entry;
        assert!(validate_rooted_bindings(&reopen(), &authorized, &graph.encode()).is_err());
        graph.rows[first_bump].entry = entry;
        validate_rooted_bindings(&reopen(), &authorized, &published).unwrap();

        // The two instances use exactly the same verified entry and layout.
        // The other activation's equal-valued cell still changes ownership.
        assert_eq!(
            graph.rows[first_bump].entry.index,
            graph.rows[second_bump].entry.index
        );
        let first_cells = graph.rows[first_bump].cells.clone();
        let second_cells = graph.rows[second_bump].cells.clone();
        graph.rows[first_bump].cells = second_cells.clone();
        graph.rows[first_read].cells = second_cells;
        graph.rows[second_bump].cells = first_cells.clone();
        graph.rows[second_read].cells = first_cells;
        assert!(validate_rooted_bindings(&reopen(), &authorized, &graph.encode()).is_err());
        validate_rooted_bindings(&reopen(), &authorized, &published).unwrap();

        // Mutate an independent, otherwise valid machine through ordinary JS.
        let mut other = reopen();
        linked_run(
            &mut other,
            "globalThis.restartAlias = globalThis.restartSecond.bump;",
        );
        assert!(validate_rooted_bindings(&other, &authorized, &published).is_err());
        validate_rooted_bindings(&reopen(), &authorized, &published).unwrap();
    }
}
