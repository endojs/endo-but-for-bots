//! Exercise the native child entry with exact Test262 subjects and a trusted harness.
use std::{env, fs, rc::Rc};

use ironhorse_compile::{
    aot_producer::envelope, compile_atoms_goal, compile_atoms_units_with_meter, Goal, ParseMeter,
};
use ironhorse_vm::{
    aot::{
        combined_source_digest, compiled_combined_metadata, ChildCatalogArtifact,
        ChildCatalogVersion, ChildGrant, ColdVerificationBudget, NativeChildCatalog, SourceBinding,
        COMBINED_PROFILE, MAPPED_SCRIPT_CONTEXT, TRUSTED_SCRIPT_CONTEXT,
    },
    parse_symbols, DeliveryCompletion, DeliveryControl, DeliveryLimits, DeliveryOutcome, Interp,
};

const LIMITS: DeliveryLimits = DeliveryLimits {
    fuel: 1_000_000_000,
    max_output_records: 1,
    max_output_bytes: 1,
};
const DISPATCH_LIMIT: usize = 1_000_000;
const ASSERTION_CONTROL: &str = "assert.sameValue(1, 2);";

fn artifact(source: &[u16], context: u16) -> Result<Vec<u8>, String> {
    let (code, symbols) =
        compile_atoms_units_with_meter(source, Goal::Script, true, ParseMeter::new())
            .map_err(|error| format!("compile: {error:?}"))?;
    let metadata = compiled_combined_metadata(&code, &symbols)
        .map_err(|error| format!("metadata: {error:?}"))?;
    let digest = combined_source_digest(context, source)
        .map_err(|error| format!("source-binding: {error:?}"))?;
    Ok(envelope(
        COMBINED_PROFILE,
        digest,
        &code,
        &symbols,
        &metadata,
    ))
}

fn binding<'a>(source: &'a [u16], wire: &[u8], context: u16) -> SourceBinding<'a> {
    SourceBinding {
        source,
        artifact_id: {
            let mut hash = ironhorse_vm::sha256::Sha256::new();
            hash.update(wire);
            hash.finalize()
        },
        context,
        entry: 0,
    }
}

fn quote(source: &str) -> String {
    let mut quoted = String::from("\"");
    for c in source.chars() {
        match c {
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            '\n' => quoted.push_str("\\n"),
            '\r' => quoted.push_str("\\r"),
            '\u{2028}' => quoted.push_str("\\u2028"),
            '\u{2029}' => quoted.push_str("\\u2029"),
            c if c.is_ascii_control() => {
                use std::fmt::Write;
                write!(quoted, "\\u{:04x}", u32::from(c)).unwrap();
            }
            c => quoted.push(c),
        }
    }
    quoted.push('"');
    quoted
}

fn run() -> Result<DeliveryOutcome, String> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [operation, harness_path, subject_path, includes] = args.as_slice() else {
        panic!("expected OPERATION HARNESS SUBJECT INCLUDES");
    };
    let subject = if operation == "assertion-control" {
        ASSERTION_CONTROL.to_owned()
    } else {
        fs::read_to_string(subject_path).unwrap()
    };
    let source: Vec<_> = subject.encode_utf16().collect();
    let wire =
        artifact(&source, MAPPED_SCRIPT_CONTEXT).map_err(|error| format!("subject-{error}"))?;
    let mapped_binding = binding(&source, &wire, MAPPED_SCRIPT_CONTEXT);
    let grant = ChildGrant {
        child: if operation == "no-grant" { 2 } else { 1 },
        artifact_id: mapped_binding.artifact_id,
    };
    let mut budget = ColdVerificationBudget::default();
    let catalog = NativeChildCatalog::new_combined_versioned_with_budget(
        ChildCatalogVersion::V2,
        &[ChildCatalogArtifact {
            wire: &wire,
            binding: mapped_binding,
        }],
        &[grant],
        &mut budget,
    )
    .map_err(|error| format!("catalog: {error:?}"))?;

    if harness_path == "-" {
        return Err("unverified-harness: exact include unavailable".into());
    }
    let harness = fs::read_to_string(harness_path).unwrap();
    let mut vm = Interp::new_native_child_delivery();
    vm.set_slot_ceiling(1_000_000).unwrap();
    vm.set_chunk_ceiling(256 * 1024 * 1024).unwrap();
    vm.install_native_child_delivery_emit(7).unwrap();
    run_trusted_setup(&mut vm, &harness).map_err(|error| format!("harness-{error}"))?;
    let preload = format!("globalThis.mappedSource = {}; void 0;", quote(&subject));
    run_trusted_setup(&mut vm, &preload).map_err(|error| format!("preload-{error}"))?;
    assert_eq!(
        vm.global_string("mappedSource").as_deref(),
        Some(subject.as_str())
    );
    vm.initialize_native_child_history(&catalog)
        .map_err(|error| format!("initialize: {error:?}"))?;

    let catalog = Rc::new(catalog);
    let mut helpers = String::from(
        "assert, Test262Error, $DONOTEVALUATE, compareArray, formatIdentityFreeValue, formatSimpleValue, isNegativeZero, isPrimitive",
    );
    for include in includes.split(',') {
        match include {
            "" | "compareArray.js" => {}
            "isConstructor.js" => helpers.push_str(", isConstructor"),
            "propertyHelper.js" => helpers.push_str(
                ", verifyProperty, verifyCallableProperty, verifyAccessorProperty, verifyEqualTo, verifyWritable, verifyNotWritable, verifyEnumerable, verifyNotEnumerable, verifyConfigurable, verifyNotConfigurable, verifyPrimordialProperty, verifyPrimordialCallableProperty, verifyPrimordialAccessorProperty",
            ),
            _ => panic!("unexpected include: {include}"),
        }
    }
    let root = format!(
        "globalThis.child = new Compartment({{ __options__: true, globals: {{ {helpers} }} }});"
    );
    let creation = deliver(&mut vm, &mut budget, &catalog, &root)
        .map_err(|error| format!("child-setup: {error}"))?;
    if creation.completion != DeliveryCompletion::Return {
        return Err(format!("child-setup: {creation:?}"));
    }
    let classifier = if operation == "no-grant" {
        "error.name === 'EvalError' && error.message === 'source not admitted' ? 3 : 4"
    } else {
        "error.constructor === Test262Error ? 2 : 4"
    };
    let root = format!(
        "let status = 1; try {{ child.evaluate(mappedSource); }} catch (error) {{ status = {classifier}; }} emit(new Uint8Array([status]));"
    );
    let outcome = deliver(&mut vm, &mut budget, &catalog, &root)?;
    if outcome.completion != DeliveryCompletion::Return {
        return Err(format!("driver-completion: {outcome:?}"));
    }
    Ok(outcome)
}

fn run_trusted_setup(vm: &mut Interp, source: &str) -> Result<(), String> {
    let (code, symbols) = compile_atoms_goal(source, Goal::Script, false)
        .map_err(|error| format!("compile: {error:?}"))?;
    let code = vm
        .relink_native_delivery(&code, &parse_symbols(&symbols))
        .map_err(|error| format!("relink: {error:?}"))?;
    let setup = vm.run_bounded(&code, DISPATCH_LIMIT as u64);
    if !setup.completed {
        return Err(format!("execution: {:?}", setup.halt));
    }
    Ok(())
}

fn deliver(
    vm: &mut Interp,
    budget: &mut ColdVerificationBudget,
    catalog: &Rc<NativeChildCatalog>,
    source: &str,
) -> Result<DeliveryOutcome, String> {
    let root: Vec<_> = source.encode_utf16().collect();
    let wire =
        artifact(&root, TRUSTED_SCRIPT_CONTEXT).map_err(|error| format!("driver-{error}"))?;
    let verified = budget
        .verify_combined_script(&wire)
        .map_err(|error| format!("driver-verifier: {error:?}"))?;
    let authorized = verified
        .authorize_root(&binding(&root, &wire, TRUSTED_SCRIPT_CONTEXT), &root)
        .map_err(|error| format!("driver-binding: {error:?}"))?;
    authorized
        .run_child_delivery_controlled(
            vm,
            LIMITS,
            DeliveryControl {
                max_dispatches: Some(DISPATCH_LIMIT as u64),
                ..DeliveryControl::default()
            },
            Rc::clone(catalog),
        )
        .map_err(|error| format!("delivery: {error:?}"))
}

fn main() {
    match run() {
        Ok(outcome) => {
            let [output] = outcome.outputs.as_slice() else {
                panic!("expected one status record: {outcome:?}");
            };
            assert_eq!(output.tag, 7);
            let verdict = match output.bytes.as_slice() {
                [1] => "pass",
                [2] => "guest-test262-error",
                [3] => "grant-refusal",
                [4] => "guest-other-throw",
                bytes => panic!("unexpected status byte {bytes:?}"),
            };
            println!(
                "{verdict}\t{}\t{}\t{}\t{}\t-",
                outcome.receipt.raw, outcome.receipt.whole, outcome.dispatched, outcome.gross_raw
            );
        }
        Err(error) => {
            let (stage, diagnostic) = error.split_once(": ").unwrap();
            println!("{stage}\t-\t-\t-\t-\t{diagnostic}");
        }
    }
}
