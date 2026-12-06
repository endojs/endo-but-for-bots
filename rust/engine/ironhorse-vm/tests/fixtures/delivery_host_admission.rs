use super::*;
use crate::value::{CHUNK_EXTENT_BYTES, SLOTS_PER_PAGE};
use crate::{BackingCommitAuthority, HostCallContext, HostCallable, HostResult, PageSource};

const LIMITS: DeliveryLimits = DeliveryLimits {
    fuel: 1_000_000,
    max_output_records: 1,
    max_output_bytes: 1,
};
const EMIT: &str = "'use strict'; emit(new Uint8Array([41]));";
const EXTERNAL: &str = "test.delivery.external";

struct SavedArenas {
    slots: Vec<Slot>,
    chunks: Vec<Vec<u8>>,
}

impl PageSource for SavedArenas {
    fn slot_page(&self, page: u32) -> Vec<Slot> {
        let start = (page * SLOTS_PER_PAGE) as usize;
        self.slots[start..(start + SLOTS_PER_PAGE as usize).min(self.slots.len())].to_vec()
    }

    fn supports_slot_records(&self) -> bool {
        true
    }

    fn slot_record(&self, index: u32) -> Slot {
        self.slots[index as usize]
    }

    fn chunk_extent(&self, extent: u32) -> Vec<u8> {
        self.chunks[extent as usize].clone()
    }
}

fn attach_arenas(vm: &mut Interp) -> BackingCommitAuthority {
    let chunk_len = vm.chunks.byte_size();
    let source = Rc::new(SavedArenas {
        slots: vm.slots.records(),
        chunks: (0..chunk_len.div_ceil(CHUNK_EXTENT_BYTES as usize))
            .map(|extent| vm.chunks.extent_bytes(extent as u32))
            .collect(),
    });
    let (slots, chunks, authority) = BackingCommitAuthority::lazy_arenas(
        vm.slots.capacity(),
        vm.slots.free_list().to_vec(),
        vm.slots.live_count(),
        chunk_len,
        source,
    )
    .unwrap();
    vm.slots = slots;
    vm.chunks = chunks;
    authority
}

fn run(
    vm: &mut Interp,
    authority: Option<&BackingCommitAuthority>,
    source: &str,
) -> Result<DeliveryOutcome, DeliveryError> {
    let (code, symbols) = ironhorse_compile::compile_atoms(source).unwrap();
    let names = crate::parse_symbols(&symbols);
    if let Some(authority) = authority {
        vm.run_indexed_native_delivery(
            authority,
            &code,
            &names,
            LIMITS,
            DeliveryControl::default(),
            |_| false,
        )
    } else {
        let code = vm.relink_native_delivery(&code, &names).unwrap();
        vm.run_native_delivery(code.into(), LIMITS)
    }
}

fn retain_closures(vm: &mut Interp, count: usize) {
    let baseline = vm.functions.len();
    run(
        vm,
        None,
        &format!(
            "'use strict'; globalThis.kept = [];
             for (let i = 0; i < {count}; i++) kept.push(() => i);"
        ),
    )
    .unwrap();
    vm.collect_garbage().unwrap();
    assert!(vm.functions.len() >= baseline + count);
}

struct NeverCalled;

impl HostCallable for NeverCalled {
    fn call<'scope>(&self, _: &mut HostCallContext<'scope>) -> HostResult<'scope> {
        panic!("native delivery must refuse registered external hosts")
    }
}

fn external_host(vm: &mut Interp) -> (crate::SlotIndex, Rc<()>, Rc<host::HostRegistry>) {
    let id = HostCallableId {
        name: EXTERNAL.to_owned(),
        abi: 1,
    };
    let registry = Rc::new(host::HostRegistry::default());
    registry
        .borrow_mut()
        .insert(id.clone(), Rc::new(NeverCalled));
    vm.attach_host_registry(&registry);
    let (root, lease) = vm.create_host_function(id, "external", 0, vec![]).unwrap();
    let Payload::Reference(owner) = vm.slots.get(root).value else {
        panic!("expected rooted external host owner");
    };
    (owner, lease, registry)
}

fn assert_refused(vm: &mut Interp, authority: Option<&BackingCommitAuthority>) {
    let dispatched = vm.n_dispatched;
    assert_eq!(
        run(vm, authority, EMIT).unwrap_err(),
        DeliveryError::Admission(Halt::Refused("delivery:external-host-function"))
    );
    assert_eq!(vm.n_dispatched, dispatched);
    assert!(vm.is_quiescent());
}

fn assert_emit(outcome: &DeliveryOutcome) {
    // Observed on the pre-index implementation across resident and indexed
    // delivery with 0, 32 and 512 retained closures.
    assert_eq!(outcome.completion, DeliveryCompletion::Return);
    assert_eq!(
        outcome.receipt,
        DeliveryReceipt {
            raw: 2_395_800,
            whole: 36,
            remaining: LIMITS.fuel - 36,
        }
    );
    assert_eq!(outcome.dispatched, 28);
    assert_eq!(outcome.gross_raw, 2_395_800);
    assert_eq!(
        outcome.outputs,
        [DeliveryOutput {
            tag: 7,
            bytes: vec![41],
        }]
    );
}

#[test]
fn delivery_host_admission_matches_with_retained_guest_closures() {
    for indexed in [false, true] {
        for count in [0, 32, 512] {
            let mut vm = Interp::new();
            vm.install_native_delivery_emit(7).unwrap();
            retain_closures(&mut vm, count);
            let authority = indexed.then(|| attach_arenas(&mut vm));
            take_delivery_host_owner_visits();
            let outcome = run(&mut vm, authority.as_ref(), EMIT).unwrap();
            assert_eq!(take_delivery_host_owner_visits(), 1);
            assert_emit(&outcome);

            let (owner, lease, _registry) = external_host(&mut vm);
            assert_refused(&mut vm, authority.as_ref());
            assert!((1..=2).contains(&take_delivery_host_owner_visits()));
            drop(lease);
            vm.collect_garbage().unwrap();
            assert!(!vm.functions.contains_key(&owner));
            assert!(vm.slots.is_free_index(owner));

            // Reuse the same owner coordinate for an ordinary guest function.
            let next = vm
                .slots
                .free_list()
                .iter()
                .rev()
                .position(|&i| i == owner.0)
                .unwrap();
            for _ in 0..next {
                vm.slots.alloc(Slot::undefined());
            }
            assert_eq!(vm.new_function(0), owner);
            let outcome = run(&mut vm, authority.as_ref(), EMIT).unwrap();
            assert_eq!(take_delivery_host_owner_visits(), 1);
            assert_emit(&outcome);
        }
    }
}

#[test]
fn delivery_host_admission_restored_and_reserved_owners() {
    for indexed in [false, true] {
        let mut vm = Interp::new();
        let authority = indexed.then(|| attach_arenas(&mut vm));
        take_delivery_host_owner_visits();
        assert!(run(&mut vm, authority.as_ref(), "'use strict'; 0;")
            .unwrap()
            .outputs
            .is_empty());
        assert_eq!(take_delivery_host_owner_visits(), 0);

        // Reconstitute emit from the same host row entry point that restore
        // uses. The standalone envelope is checked after installing the row.
        let key = vm.environment_symbol(SymbolName::from(EMIT_NAME)).unwrap();
        let owner = vm.slots.alloc(Slot::instance(vm.function_proto));
        let emit = Slot::of(Kind::Reference, Payload::Reference(owner));
        assert!(vm.define_global_id(key, emit));
        let property = vm.environment.global_props[&key];
        vm.slots.get_mut(property).flag |= XS_DONT_DELETE_FLAG | XS_DONT_SET_FLAG;
        let row = HostFunctionRow {
            owner: owner.0,
            service: EMIT_SERVICE.to_owned(),
            abi: 7,
            name: EMIT_NAME.to_owned(),
            arity: 1,
            name_chunk: vm.alloc_str_text(EMIT_NAME).0,
            captures: Vec::new(),
        };
        vm.restore_host_functions(std::slice::from_ref(&row))
            .unwrap();
        vm.restore_shared_machine(Some(SharedMachineSnapshot {
            default_global: crate::SlotIndex::NULL.0,
            current_global: crate::SlotIndex::NULL.0,
            host_functions: vec![row],
            ..SharedMachineSnapshot::default()
        }))
        .unwrap();
        assert_emit(&run(&mut vm, authority.as_ref(), EMIT).unwrap());
        assert_eq!(take_delivery_host_owner_visits(), 1);

        // Both canonical emit rows are admitted, but a row merely naming the
        // reserved service fails if its arity violates the canonical contract.
        let id = HostCallableId {
            name: EMIT_SERVICE.to_owned(),
            abi: 7,
        };
        vm.create_host_function_value(id.clone(), EMIT_NAME, 1, Vec::new());
        assert_emit(&run(&mut vm, authority.as_ref(), EMIT).unwrap());
        assert_eq!(take_delivery_host_owner_visits(), 2);
        vm.create_host_function_value(id, EMIT_NAME, 0, Vec::new());
        assert_refused(&mut vm, authority.as_ref());
        assert!((1..=3).contains(&take_delivery_host_owner_visits()));
    }
}
