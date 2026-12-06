use super::*;
use crate::{DeliveryCompletion, DeliveryError, DeliveryLimits, DeliveryOutcome, DeliveryReceipt};
use std::fmt::Write;

const LIMITS: DeliveryLimits = DeliveryLimits {
    fuel: 1_000_000,
    max_output_records: 1,
    max_output_bytes: 1,
};
const KNOWN: &str = "'use strict'; emit(new Uint8Array([lookupValue]));";
const NEW: &str =
    "'use strict'; emit(new Uint8Array([lookupValue + ({lookupNovel:1}).lookupNovel]));";

fn compile(source: &str) -> (Vec<u8>, Vec<SymbolName>) {
    let (code, symbols) =
        ironhorse_compile::compile_atoms_goal(source, ironhorse_compile::Goal::Script, true)
            .unwrap();
    (code, crate::parse_symbols(&symbols))
}

fn deliver(vm: &mut Interp, (code, names): &(Vec<u8>, Vec<SymbolName>)) -> DeliveryOutcome {
    let code = vm.relink_native_delivery(code, names).unwrap();
    vm.run_native_delivery(Rc::from(code), LIMITS).unwrap()
}

fn machine(padding: usize) -> Interp {
    let mut vm = Interp::new();
    let (boot, names) = compile("lockdown();");
    vm.link_intrinsics(&names);
    vm.install_native_delivery_emit(7).unwrap();
    assert!(vm.run(&boot).completed);
    let mut source = String::from("'use strict';");
    for index in 0..padding {
        write!(source, "globalThis.lookupPad{index} = {index};").unwrap();
    }
    for seed in [source.as_str(), "globalThis.lookupValue = 40;"] {
        let outcome = deliver(&mut vm, &compile(seed));
        assert_eq!(outcome.completion, DeliveryCompletion::Return);
        assert!(outcome.outputs.is_empty());
    }
    vm
}

fn assert_outcome(outcome: DeliveryOutcome, raw: u64, whole: u64, dispatches: u64, value: u8) {
    assert_eq!(outcome.completion, DeliveryCompletion::Return);
    assert_eq!(
        outcome.receipt,
        DeliveryReceipt {
            raw,
            whole,
            remaining: LIMITS.fuel - whole,
        }
    );
    assert_eq!(outcome.dispatched, dispatches);
    assert_eq!(outcome.gross_raw, u128::from(raw));
    assert_eq!(outcome.outputs.len(), 1);
    assert_eq!(outcome.outputs[0].tag, 7);
    assert_eq!(outcome.outputs[0].bytes, [value]);
}

#[test]
fn relink_work_is_independent_of_retained_names_for_known_artifacts() {
    use crate::interp::link::take_relink_work;

    let known = compile(KNOWN);
    let novel = compile(NEW);
    for padding in [0, 32, 512] {
        let mut vm = machine(padding);
        let historical = vm.symbol_names.len();
        assert_eq!(historical, 469 + padding);
        take_relink_work();

        assert_outcome(deliver(&mut vm, &known), 2_461_336, 37, 29, 40);
        let work = take_relink_work();
        assert_eq!(work.artifact_lookups, 4);
        assert_eq!(work.historical_copies, 0);
        assert_eq!(work.historical_probes, 0);
        assert_eq!(work.historical_hash_bytes, 0);
        assert_eq!(work.novel_appends, 0);
        assert_eq!(work.full_rebinds, 0);

        assert_outcome(deliver(&mut vm, &novel), 3_084_720, 47, 38, 41);
        let work = take_relink_work();
        assert_eq!(work.artifact_lookups, 5);
        assert_eq!(work.historical_copies, 0);
        assert_eq!(work.historical_probes, 0);
        assert_eq!(work.historical_hash_bytes, 0);
        assert_eq!(work.novel_appends, 1);
        assert_eq!(work.full_rebinds, 0);
    }
}

#[test]
fn generic_crank_keeps_positional_relink_receipts() {
    let mut vm = machine(32);
    for (input, raw, whole, dispatches, value) in
        [(KNOWN, 2_461_336, 37, 29, 40), (NEW, 3_084_720, 47, 38, 41)]
    {
        let (code, names) = compile(input);
        let code = vm.relink_crank(&code, &names).unwrap();
        assert_outcome(
            vm.run_native_delivery(Rc::from(code), LIMITS).unwrap(),
            raw,
            whole,
            dispatches,
            value,
        );
    }
}

fn assert_unchanged_refusal(vm: &mut Interp, code: &[u8], names: &[SymbolName], halt: Halt) {
    use crate::interp::link::take_relink_work;

    let before = vm.program_symbol_names().to_vec();
    let floor = vm.installed_names_floor();
    let slots = vm.slots.records();
    let chunks = vm.chunks.byte_size();
    let dispatched = vm.n_dispatched;
    take_relink_work();
    assert_eq!(
        vm.relink_native_delivery(code, names).unwrap_err(),
        DeliveryError::UnchangedAdmission(halt)
    );
    let work = take_relink_work();
    assert_eq!(work.historical_copies, 0);
    assert_eq!(work.novel_appends, 0);
    assert_eq!(work.full_rebinds, 0);
    assert_eq!(vm.program_symbol_names(), before);
    assert_eq!(vm.installed_names_floor(), floor);
    assert_eq!(vm.slots.records(), slots);
    assert_eq!(vm.chunks.byte_size(), chunks);
    assert_eq!(vm.n_dispatched, dispatched);
}

#[test]
fn relink_preserves_positional_ids_and_preflight_refusals() {
    use crate::interp::link::take_relink_work;

    let mut vm = machine(0);
    let first = *vm.symbol_ids.get("lookupValue").unwrap();
    let late = vm.intern_key_unmetered("lookupLate").unwrap();
    let mut names = vm.program_symbol_names().to_vec();
    names.push("lookupValue".into());
    let duplicate = names.len() as u16;
    let slots = std::mem::take(&mut vm.slots);
    let chunks = std::mem::take(&mut vm.chunks);
    let meter = vm.meter_state();
    vm.restore_snapshot_state(slots, chunks, vec![], names.clone(), meter)
        .unwrap();
    assert_eq!(vm.symbol_ids.get("lookupValue"), Some(&first));

    let get = |id: u16| {
        let [low, high] = id.to_le_bytes();
        [Opcode::XS_CODE_GET_PROPERTY as u8, low, high]
    };
    assert_eq!(
        vm.relink_native_delivery(&get(duplicate), &names).unwrap(),
        get(duplicate)
    );
    let subset = ["lookupValue".into()];
    assert_eq!(
        vm.relink_native_delivery(&get(1), &subset).unwrap(),
        get(first)
    );

    vm.symbol_ids.insert("lookupValue", duplicate);
    assert!(!vm.symbol_ids.is_positional());
    take_relink_work();
    let requested = [
        "lookupValue".into(),
        "lookupLate".into(),
        "lookupValue".into(),
    ];
    assert_eq!(
        vm.relink_native_delivery(&[get(1), get(2), get(3), get(0)].concat(), &requested)
            .unwrap(),
        [get(first), get(late), get(first), get(0)].concat()
    );
    let fallback = take_relink_work();
    assert_eq!(fallback.artifact_lookups, 3);
    assert_eq!(fallback.historical_probes, usize::from(late));
    assert_eq!(fallback.historical_copies, 0);
    let hashed_bytes: usize = names[..usize::from(late)]
        .iter()
        .map(|name| name.as_bytes().len())
        .filter(|len| requested.iter().any(|name| name.as_bytes().len() == *len))
        .sum();
    assert_eq!(fallback.historical_hash_bytes, hashed_bytes);

    let (code, mut nested_names) = compile(
        "globalThis.makeLookup = () => ({lookupNested: 5}).lookupNested;
         emit(new Uint8Array([makeLookup()]));",
    );
    let nested_name = SymbolName::from("lookupNested");
    let original = nested_names
        .iter()
        .position(|name| *name == nested_name)
        .unwrap() as u16
        + 1;
    nested_names.push(nested_name.clone());
    let alias = nested_names.len() as u16;
    let code = crate::opcode::remap_ids(&code, |id| Some(if id == original { alias } else { id }))
        .unwrap();
    let historical = vm.symbol_names.len();
    take_relink_work();
    let outcome = deliver(&mut vm, &(code, nested_names));
    let work = take_relink_work();
    assert_eq!(work.full_rebinds, 1);
    assert_eq!(work.historical_copies, historical);
    assert_eq!(outcome.completion, DeliveryCompletion::Return);
    assert_eq!(outcome.outputs[0].bytes, [5]);
    assert_eq!(
        vm.program_symbol_names()
            .iter()
            .filter(|name| **name == nested_name)
            .count(),
        1
    );
    assert_eq!(
        vm.relink_native_delivery(&get(1), &subset).unwrap(),
        get(first)
    );

    let (code, names) = compile(NEW);
    let incomplete = &names[..names.len() - 1];
    assert_unchanged_refusal(
        &mut vm,
        &code,
        incomplete,
        Halt::Decode(DecodeError::InvalidSymbols),
    );
    let next = vm.next_symbol_key_id;
    let len = vm.symbol_names.len();
    vm.next_symbol_key_id = (len + PROPERTY_KEY_RESERVE + 1) as u16;
    let table_full = Halt::Refused("property-key:id-space-exhausted");
    assert_unchanged_refusal(&mut vm, &code, incomplete, table_full.clone());
    vm.next_symbol_key_id += 1;
    let template_and_name = [
        Opcode::XS_CODE_TEMPLATE_CACHE as u8,
        Opcode::XS_CODE_GET_PROPERTY as u8,
        1,
        0,
    ];
    assert_unchanged_refusal(
        &mut vm,
        &template_and_name,
        &["freshTemplateName".into()],
        table_full,
    );
    vm.next_symbol_key_id = next;
    assert_outcome(deliver(&mut vm, &(code, names)), 3_084_720, 47, 38, 41);
}
