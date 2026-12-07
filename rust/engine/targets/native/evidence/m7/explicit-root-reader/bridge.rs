// This module is added only to the two disposable integration-test builds.
use super::{bytes, DeliveryMachine, Limits, Packet, Program, SqliteHeapStore, StoreError, FUEL};
use ironhorse_snapshot::publication::PublicationSnapshot;
use ironhorse_snapshot::SnapshotError;
use std::{env, path::Path};

const TRANSACTIONS: &[&[u8]] = &[b"reader seed", b"first delivery", b"second delivery"];

fn check_state(state: &PublicationSnapshot, frontier: usize) {
    let expected: &[&[&[u8]]] = if SUCCESSOR {
        &[&[&[31, 73], &[32, 73], &[33, 73]], &[&[73]]]
    } else {
        &[&[&[2, 2, 0, 7, 1]], &[&[3, 3, 0, 7, 1]]]
    };
    assert_eq!(state.frontier, frontier as u64);
    assert_eq!(state.transaction, TRANSACTIONS[frontier]);
    assert_eq!(state.pending.len(), frontier);
    assert_eq!(
        state.last_proof,
        state.pending.last().map(|batch| batch.proof)
    );
    for (index, batch) in state.pending.iter().enumerate() {
        assert_eq!(bytes(batch), expected[index]);
        assert_eq!(batch.proof.id, [u8::try_from(index + 1).unwrap(); 16]);
        assert_eq!(
            batch.proof.committed.revision,
            batch.proof.expected.revision + 1
        );
        if index > 0 {
            assert_eq!(
                batch.proof.expected,
                state.pending[index - 1].proof.committed
            );
        }
        for record in 0..batch.effects.len() {
            assert_eq!(
                batch.occurrence_id(record),
                Some((batch.proof.committed.heap, record))
            );
        }
    }
    if let Some(proof) = state.last_proof {
        assert_eq!(proof.committed, state.head);
    }
}

#[test]
fn reader_boundary_worker() {
    let action = env::var("IH_EXPLICIT_READER_TEST_ACTION").unwrap();
    let path = env::var_os("IH_EXPLICIT_READER_TEST_PATH").unwrap();
    let path = Path::new(&path);
    let program = reader_program();
    let limits = Limits::default();
    let profile = program.profile_for(limits);
    if action == "refuse" {
        assert!(matches!(
            SqliteHeapStore::open_allocator_collection_publication(path, profile),
            Err(StoreError::Snapshot(
                SnapshotError::SignatureMismatch { .. }
            )),
        ));
        println!("READER_RESULT typed SignatureMismatch");
        return;
    }

    let (store, start) = match action.as_str() {
        "create" => (
            SqliteHeapStore::create_allocator_collection_publication(path, profile).unwrap(),
            0,
        ),
        "advance" | "inspect" => (
            SqliteHeapStore::open_allocator_collection_publication(path, profile).unwrap(),
            if action == "advance" { 1 } else { 2 },
        ),
        _ => panic!("unrecognized reader test action: {action}"),
    };
    let mut machine = if start == 0 {
        DeliveryMachine::create_indexed(store, program, limits, TRANSACTIONS[0]).unwrap()
    } else {
        DeliveryMachine::resume_indexed(store, program, limits).unwrap()
    };
    let prior = machine.committed().unwrap();
    check_state(&prior, start);
    assert_eq!(machine.usage().inputs, 0);
    if action != "inspect" {
        let input = match (SUCCESSOR, start) {
            (true, 0) => "throw",
            (true, 1) => "readThrowWrite",
            (false, _) => "point",
            _ => unreachable!(),
        };
        let frontier = start + 1;
        let receipt = machine.deliver(frontier as u64, input, FUEL).unwrap();
        assert_eq!(machine.committed().unwrap(), prior);
        machine
            .publish(
                [u8::try_from(frontier).unwrap(); 16],
                TRANSACTIONS[frontier],
            )
            .unwrap();
        let state = machine.committed().unwrap();
        check_state(&state, frontier);
        assert_eq!(&state.pending[..start], prior.pending);
        assert_eq!(state.last_proof.unwrap().expected, prior.head);
        machine.into_store().close().unwrap();
        println!(
            "READER_RESULT {action} frontier={frontier} input={input} raw={} whole={}",
            receipt.raw, receipt.whole,
        );
    } else {
        machine.into_store().close().unwrap();
        println!("READER_RESULT inspect frontier=2");
    }
}
