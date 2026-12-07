// Inserted into the existing scale test module in a disposable checkout.
#[test]
#[ignore = "invoked by the external SQLite pager comparison"]
fn public_pager_window() {
    let shape = std::env::var("IH_WINDOW_SHAPE").unwrap();
    let case = match shape.as_str() {
        "fulfill" => fulfillment_case(),
        "reject" => rejection::rejection_case(),
        _ => panic!("unknown history shape"),
    };
    let path = std::path::PathBuf::from(std::env::var_os("IH_WINDOW_DATABASE").unwrap());
    let size: u64 = std::env::var("IH_WINDOW_SIZE").unwrap().parse().unwrap();
    assert!(matches!(size, 1_024 | 1_000_000));
    let point = match std::env::var("IH_WINDOW_OPERATION").unwrap().as_str() {
        "point" => true,
        "empty" => false,
        _ => panic!("unknown probe"),
    };
    let program = case.packet.program();
    let profile = program.profile();
    eprintln!("WINDOW begin");
    let store = SqliteHeapStore::open_allocator_collection_publication(&path, profile).unwrap();
    eprintln!("WINDOW opened");
    let mut machine = DeliveryMachine::resume_indexed(store, program, Limits::default()).unwrap();
    eprintln!("WINDOW attached");
    let before = machine.committed().unwrap();
    let expected_frontier = size / ENTRIES_PER_FILL + 1 + case.prefix.len() as u64 + 1 + 3;
    assert_eq!(before.frontier, expected_frontier);
    assert_eq!(before.pending.len(), 2);
    assert_eq!(bytes(&before.pending[0]), case.group_effects);
    assert_eq!(bytes(&before.pending[1]), [&[11, 7][..], &[111, 7]]);
    eprintln!("WINDOW validated");
    if point {
        let frontier = before.frontier + 1;
        let receipt = machine.deliver(frontier, "probe", FUEL).unwrap();
        eprintln!("WINDOW delivered");
        machine.publish(id(frontier), b"scale probe").unwrap();
        eprintln!("WINDOW published");
        let after = machine.committed().unwrap();
        assert_eq!(after.frontier, frontier);
        assert_eq!(after.pending.len(), 3);
        assert_eq!(after.pending[..2], before.pending);
        let effects = bytes(&after.pending[2]);
        assert_eq!(effects, case.probe_effects);
        eprintln!("WINDOW checked");
        eprintln!("RESULT profile={} frontier={frontier} raw={} whole={} effects={effects:?}",
            hex(&profile), receipt.raw, receipt.whole);
    } else {
        eprintln!("RESULT profile={} frontier={expected_frontier}", hex(&profile));
    }
    let store = machine.into_store();
    if point {
        let counts = store.trial_read_counts();
        check_cold_reads(counts);
        eprintln!("READS key={} rows={} slots={} pages={} extents={}",
            counts.key_reads, counts.rows, counts.slot_records, counts.slot_pages, counts.chunk_extents);
    }
    eprintln!("WINDOW detached");
    store.close().unwrap();
    eprintln!("WINDOW closed");
}
