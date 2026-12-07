//! Shared caller-side checks for the ordinary heap stores.
use ironhorse_snapshot::machine::{begin_store_session, checkpoint_to_store, resume_from_store};
use ironhorse_snapshot::store::{HeapStore, StoreError};
use ironhorse_snapshot::Signature;
use ironhorse_vm::{
    parse_symbols, DeliveryCompletion, DeliveryError, DeliveryLimits, DeliveryOutcome,
    DeliveryOutput, DeliveryQuota, Interp,
};

const TAG: u32 = 7;
const LIMITS: DeliveryLimits = DeliveryLimits {
    fuel: 1_000_000,
    max_output_records: 10,
    max_output_bytes: 1024,
};

fn signature() -> Signature {
    Signature::new("ironhorse-native-delivery-checkpoint")
}

fn run(
    vm: &mut Interp,
    source: &str,
    limits: DeliveryLimits,
) -> Result<DeliveryOutcome, DeliveryError> {
    let (code, symbols) = ironhorse_compile::compile_atoms(source).unwrap();
    let code = vm.relink_native_delivery(&code, &parse_symbols(&symbols))?;
    vm.run_native_delivery(code.into(), limits)
}

pub fn seed_and_fail(store: &mut dyn HeapStore) {
    let sig = signature();
    let mut vm = Interp::new();
    vm.install_native_delivery_emit(TAG).unwrap();
    let mut session = begin_store_session(vm, &sig, store)
        .unwrap_or_else(|(_, error)| panic!("begin ordinary store session: {error:?}"));
    let initial = store.manifest().unwrap();
    let seed = run(
        session.machine_mut(),
        r#"'use strict';
        globalThis.trace = 'seed';
        const pending = new Promise(resolve => { globalThis.release = resolve; });
        (async () => {
            await pending;
            globalThis.trace += ':resumed';
            emit(new Uint8Array([42]));
        })();
        throw 99;"#,
        LIMITS,
    )
    .unwrap();
    assert_eq!(seed.completion, DeliveryCompletion::Throw);
    assert!(seed.outputs.is_empty());
    assert!(session.machine().is_quiescent());
    assert!(!session.machine().has_pending_jobs());
    assert_eq!(store.manifest().unwrap(), initial);

    checkpoint_to_store(&mut session, &sig, store).unwrap();
    let committed = store.manifest().unwrap();
    assert_eq!(committed.epoch, initial.epoch + 1);
    let failed = run(
        session.machine_mut(),
        r#"'use strict';
        trace += ':failed';
        emit(new Uint8Array([99]));
        release();
        Promise.resolve().then(() => { trace += ':unexpected'; });
        emit(new Uint8Array([100]));"#,
        DeliveryLimits {
            max_output_records: 1,
            ..LIMITS
        },
    );
    assert!(matches!(
        failed,
        Err(DeliveryError::Quota {
            resource: DeliveryQuota::OutputRecords,
            limit: 1,
            ..
        })
    ));
    // The first output was staged, but refusal returns only the error.
    // Guest and job mutations are still live until the caller discards the VM.
    assert_eq!(
        session.machine().global_string("trace").as_deref(),
        Some("seed:failed")
    );
    assert!(session.machine().has_pending_jobs());
    assert!(!session.machine().is_quiescent());
    assert_eq!(
        checkpoint_to_store(&mut session, &sig, store),
        Err(StoreError::MachineNotQuiescent)
    );
    assert_eq!(store.manifest().unwrap(), committed);
}

pub fn restore_and_continue(store: &mut dyn HeapStore) {
    let sig = signature();
    let committed = store.manifest().unwrap();
    let mut session = resume_from_store(store, &sig).unwrap();
    assert_eq!(session.machine().native_delivery_emit_tag(), Some(TAG));
    assert_eq!(
        session.machine().global_string("trace").as_deref(),
        Some("seed")
    );
    assert!(session.machine().is_quiescent());
    assert!(!session.machine().has_pending_jobs());
    let receipt_before = session.machine().meter_index();

    let continued = run(
        session.machine_mut(),
        "'use strict'; release(); release();",
        LIMITS,
    )
    .unwrap();
    assert_eq!(continued.completion, DeliveryCompletion::Return);
    assert_eq!(
        continued.outputs,
        [DeliveryOutput {
            tag: TAG,
            bytes: vec![42]
        }]
    );
    assert_eq!(
        session.machine().global_string("trace").as_deref(),
        Some("seed:resumed")
    );
    assert_eq!(
        session.machine().meter_index() - receipt_before,
        continued.receipt.raw
    );
    assert_eq!(store.manifest().unwrap(), committed);

    checkpoint_to_store(&mut session, &sig, store).unwrap();
    assert_eq!(store.manifest().unwrap().epoch, committed.epoch + 1);
    let mut resumed = resume_from_store(store, &sig).unwrap();
    assert_eq!(
        resumed.machine().meter_state(),
        session.machine().meter_state()
    );
    assert_eq!(resumed.machine().native_delivery_emit_tag(), Some(TAG));
    assert_eq!(
        resumed.machine().global_string("trace").as_deref(),
        Some("seed:resumed")
    );
    let again = run(resumed.machine_mut(), "'use strict'; release();", LIMITS).unwrap();
    assert_eq!(again.completion, DeliveryCompletion::Return);
    assert!(again.outputs.is_empty());
}
