#[test]
fn row_limit_feasibility() {
    for (cold, size) in [(true, 4096), (true, 4097)] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("row-limit.db");
        let catalog = program(size);
        let profile = catalog.profile();
        let store = SqliteHeapStore::create_collection_publication(&path, profile).unwrap();
        let mut machine =
            DeliveryMachine::create_indexed(store, catalog, Limits::default(), b"geometry seed")
                .unwrap();
        let point = machine.deliver(1, "point", FUEL).unwrap();
        publish(&mut machine, 1, 1, &[BEFORE]);
        let store = machine.into_store();
        let manifest = store.manifest().unwrap();
        println!(
            "feasibility limit={} n={size} cold={cold} slots={} live={} chunks={} epoch={}",
            ironhorse_vm::NATIVE_COLLECTION_MAX_ROWS,
            manifest.slot_count,
            manifest.slot_live,
            manifest.chunk_len,
            manifest.epoch
        );
        assert_eq!(
            store.mutable_map_directory().unwrap().0[0].count as usize,
            size
        );
        store.close().unwrap();

        let open = || SqliteHeapStore::open_collection_publication(&path, profile).unwrap();
        let store = open();
        store.start_trial_read_trace();
        let mut machine =
            DeliveryMachine::resume_indexed(store, program(size), Limits::default()).unwrap();
        let before = machine.committed().unwrap();
        if size > ironhorse_vm::NATIVE_COLLECTION_MAX_ROWS as usize {
            assert_geometry_refusal(&mut machine, 2);
        } else {
            match machine.collect(2, FUEL) {
                Err(error) => {
                    println!("feasibility stage refused n={size} error={error:?}");
                    assert_eq!(machine.committed().unwrap(), before);
                }
                Ok(receipt) => {
                    let usage = machine.usage();
                    println!(
                        "feasibility staged n={size} receipt={receipt:?} reserve={} spent={}",
                        usage.recovery_reserve, usage.recovery_spent
                    );
                    assert_eq!(usage.output_records, 0);
                    let published = machine.publish([2; 16], &[2]);
                    println!("feasibility publish n={size} result={published:?}");
                    match published {
                        Ok(()) => {
                            assert_eq!(machine.committed().unwrap().frontier, 2);
                            let store = machine.into_store();
                            println!(
                                "feasibility published counts n={size} {:?}",
                                store.trial_read_counts()
                            );
                            store.close().unwrap();
                            let mut machine = DeliveryMachine::resume_indexed(
                                open(),
                                program(size),
                                Limits::default(),
                            )
                            .unwrap();
                            machine.notify_finalizations(3, FUEL).unwrap();
                            publish(&mut machine, 3, 3, &[BEFORE, FINALIZER, FINALIZER_REACTION]);
                            let next = machine.deliver(4, "point", FUEL).unwrap();
                            assert_eq!(next, point);
                            println!("feasibility next point n={size} ordinal=4 receipt={next:?}");
                            publish(
                                &mut machine,
                                4,
                                4,
                                &[BEFORE, FINALIZER, FINALIZER_REACTION, BEFORE],
                            );
                            continue;
                        }
                        Err(_) => assert_eq!(machine.committed().unwrap(), before),
                    }
                }
            }
        }
        let store = machine.into_store();
        println!(
            "feasibility predecessor counts n={size} {:?}",
            store.trial_read_counts()
        );
        store.close().unwrap();
        let mut machine =
            DeliveryMachine::resume_indexed(open(), program(size), Limits::default()).unwrap();
        let next = machine.deliver(2, "point", FUEL).unwrap();
        assert_eq!(next, point);
        println!("feasibility next point n={size} ordinal=2 receipt={next:?}");
        publish(&mut machine, 2, 2, &[BEFORE, BEFORE]);
    }
}
