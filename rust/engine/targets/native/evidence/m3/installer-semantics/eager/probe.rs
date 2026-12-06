use ironhorse_compile::{compile_atoms, compile_atoms_goal, Goal};
use ironhorse_snapshot::machine::{
    begin_publication_store_session, checkpoint_publication_to_store, resume_publication_from_store,
};
use ironhorse_snapshot::publication::PublicationRequest;
use ironhorse_snapshot::store::{HeapStore, MemoryStore};
use ironhorse_snapshot::Signature;
use ironhorse_vm::{parse_symbols, DeliveryCompletion, DeliveryControl, DeliveryLimits, Interp};

#[test]
fn inspect_eager_vocabulary_on_native_boot() {
    const PROFILE: [u8; 32] = [7; 32];
    let signature = Signature::new("eager-vocabulary");
    let mut vm = Interp::new();
    let (code, names) = compile_atoms("lockdown();").unwrap();
    vm.link_intrinsics(&parse_symbols(&names));
    vm.install_native_delivery_emit(7).unwrap();
    assert!(vm.run(&code).completed);
    println!("=== fresh locked boot ===");
    vm.observe_eager_vocabulary();

    let mut store = MemoryStore::new();
    let mut session = begin_publication_store_session(vm, &signature, &mut store, PROFILE, b"")
        .map_err(|(_, err)| err)
        .unwrap();
    let original = store.read_publication(PROFILE).unwrap();
    let (code, names) =
        compile_atoms_goal(r#"JSON.parse('{"coldEagerProbe":0}');"#, Goal::Script, true).unwrap();
    let vm = session.machine_mut();
    let code = vm
        .relink_native_delivery(&code, &parse_symbols(&names))
        .unwrap();
    let outcome = vm
        .run_combined_lookup_delivery_controlled(
            code.into(),
            DeliveryLimits {
                fuel: 1_000_000,
                max_output_records: 0,
                max_output_bytes: 0,
            },
            DeliveryControl::default(),
        )
        .unwrap();
    assert_eq!(outcome.completion, DeliveryCompletion::Return);
    assert_eq!(
        vm.program_symbol_names().len(),
        vm.installed_names_floor() as usize + 1
    );
    println!("=== live before commit ===");
    vm.observe_eager_vocabulary();

    session.set_cranks(1);
    let request = PublicationRequest {
        expected: original.head,
        profile: PROFILE,
        id: [1; 16],
        input_count: 1,
        input_digest: [2; 32],
        effects: Vec::new(),
        transaction: Vec::new(),
    };
    checkpoint_publication_to_store(&mut session, &signature, &mut store, &request).unwrap();
    drop(session);
    let (restored, metadata) = resume_publication_from_store(&store, &signature, PROFILE).unwrap();
    assert_eq!(metadata.frontier, 1);
    let vm = restored.machine();
    assert_eq!(
        vm.program_symbol_names().len(),
        vm.installed_names_floor() as usize + 1
    );
    println!("=== cold committed MemoryStore resume ===");
    vm.observe_eager_vocabulary();
}
