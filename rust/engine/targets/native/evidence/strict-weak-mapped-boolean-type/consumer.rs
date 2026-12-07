//! Compiler-free replay of the disposable Boolean/type grammar packet.
use std::{
    env, fs,
    path::{Path, PathBuf},
    rc::Rc,
};

use ironhorse_vm::{
    aot::{
        ChildCatalogArtifact, ChildGrant, ColdVerificationBudget, NativeChildCatalog,
        SourceBinding, MAPPED_SCRIPT_CONTEXT, TRUSTED_SCRIPT_CONTEXT,
    },
    parse_symbols,
    sha256::Sha256,
    DeliveryCompletion, DeliveryControl, DeliveryLimits, DeliveryOutcome, Interp,
};

const DISPATCH_LIMIT: u64 = 1_000_000;
const LIMITS: DeliveryLimits = DeliveryLimits {
    fuel: 1_000_000_000,
    max_output_records: 1,
    max_output_bytes: 1,
};

fn read(directory: &Path, name: &str) -> Vec<u8> {
    fs::read(directory.join(name)).unwrap()
}

fn units(directory: &Path, name: &str) -> Vec<u16> {
    let bytes = read(directory, &format!("{name}.units"));
    assert_eq!(bytes.len() % 2, 0);
    bytes
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect()
}

fn binding<'s>(source: &'s [u16], wire: &[u8], context: u16) -> SourceBinding<'s> {
    let mut hash = Sha256::new();
    hash.update(wire);
    SourceBinding {
        artifact_id: hash.finalize(),
        source,
        context,
        entry: 0,
    }
}

fn run(directory: &Path) -> Result<(DeliveryOutcome, [u8; 32]), String> {
    let child = read(directory, "child");
    let [occurrence @ (1 | 2)] = child.as_slice() else {
        panic!("expected one harness occurrence")
    };
    let source = units(directory, "mapped");
    let wire = read(directory, "mapped.aot");
    let source_binding = binding(&source, &wire, MAPPED_SCRIPT_CONTEXT);
    let artifact_id = source_binding.artifact_id;
    let mut budget = ColdVerificationBudget::default();
    let catalog = Rc::new(
        NativeChildCatalog::new_boolean_type_trial_with_budget(
            &[ChildCatalogArtifact {
                wire: &wire,
                binding: source_binding,
            }],
            &[ChildGrant {
                artifact_id,
                child: u32::from(*occurrence),
            }],
            &mut budget,
        )
        .unwrap(),
    );
    let mut vm = Interp::new_native_child_delivery();
    vm.set_slot_ceiling(1_000_000).unwrap();
    vm.set_chunk_ceiling(256 * 1024 * 1024).unwrap();
    vm.install_native_child_delivery_emit(7).unwrap();
    for setup in ["harness", "preload"] {
        let code = read(directory, &format!("{setup}.code"));
        let symbols = read(directory, &format!("{setup}.symbols"));
        let linked = vm
            .relink_native_delivery(&code, &parse_symbols(&symbols))
            .unwrap();
        assert!(vm.run_bounded(&linked, DISPATCH_LIMIT).completed);
    }
    assert_eq!(
        vm.global_string("mappedSource").unwrap(),
        String::from_utf16(&source).unwrap()
    );
    vm.initialize_native_child_history(&catalog).unwrap();
    let mut deliver = |stage: &str| {
        let units = units(directory, stage);
        let wire = read(directory, &format!("{stage}.aot"));
        let script = budget.verify_combined_script(&wire).unwrap();
        let authorized = script
            .authorize_root(&binding(&units, &wire, TRUSTED_SCRIPT_CONTEXT), &units)
            .unwrap();
        authorized
            .run_child_delivery_controlled(
                &mut vm,
                LIMITS,
                DeliveryControl {
                    max_dispatches: Some(DISPATCH_LIMIT),
                    ..DeliveryControl::default()
                },
                Rc::clone(&catalog),
            )
            .map_err(|error| format!("{error:?}"))
    };
    assert_eq!(
        deliver("create").unwrap().completion,
        DeliveryCompletion::Return
    );
    Ok((deliver("evaluate")?, artifact_id))
}

fn main() {
    let directory = PathBuf::from(env::args_os().nth(1).unwrap());
    match run(&directory) {
        Ok((outcome, id)) => {
            assert_eq!(outcome.completion, DeliveryCompletion::Return);
            let [output] = outcome.outputs.as_slice() else {
                panic!("expected one status record")
            };
            assert_eq!(output.tag, 7);
            let verdict = match output.bytes.as_slice() {
                [1] => "pass",
                [2] => "guest-test262-error",
                [3] => "grant-refusal",
                [4] => "guest-other-throw",
                other => panic!("unexpected status record {other:?}"),
            };
            let artifact = id
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>();
            println!(
                "{verdict}\t{}\t{}\t{}\t{}\t-\t{artifact}",
                outcome.receipt.raw, outcome.receipt.whole, outcome.dispatched, outcome.gross_raw
            );
        }
        Err(error) => println!("delivery\t-\t-\t-\t-\t{error}"),
    }
}
