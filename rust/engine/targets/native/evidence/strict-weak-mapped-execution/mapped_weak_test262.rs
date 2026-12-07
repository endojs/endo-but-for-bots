//! Exercise the native child entry with exact Test262 subjects and a trusted harness.
use std::{env, fs, rc::Rc};

use ironhorse_compile::{
    aot_producer::envelope, compile_atoms_goal, compile_atoms_units_with_meter, Goal, ParseMeter,
};
use ironhorse_vm::{
    aot::{
        combined_source_digest, compiled_combined_metadata, compiled_root_driver_metadata,
        compiled_rooted_metadata, mapped_script_source_digest, root_driver_source_digest,
        ChildCatalogArtifact, ChildCatalogVersion, ChildGrant, ColdVerificationBudget,
        NativeChildCatalog, SourceBinding, COMBINED_PROFILE, MAPPED_SCRIPT_CONTEXT, ROOTED_PROFILE,
        ROOT_DRIVER_PROFILE, TRUSTED_SCRIPT_CONTEXT,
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

#[derive(Clone, Copy, PartialEq)]
enum Profile {
    Combined,
    Rooted,
}

fn artifact(source: &[u16], context: u16, profile: Profile) -> Result<Vec<u8>, String> {
    let (code, symbols) =
        compile_atoms_units_with_meter(source, Goal::Script, true, ParseMeter::new())
            .map_err(|error| format!("compile: {error:?}"))?;
    let (wire_profile, metadata, digest) = match (profile, context) {
        (Profile::Combined, _) => (
            COMBINED_PROFILE,
            compiled_combined_metadata(&code, &symbols),
            combined_source_digest(context, source),
        ),
        (Profile::Rooted, MAPPED_SCRIPT_CONTEXT) => (
            ROOTED_PROFILE,
            compiled_rooted_metadata(&code, &symbols),
            mapped_script_source_digest(source),
        ),
        (Profile::Rooted, TRUSTED_SCRIPT_CONTEXT) => (
            ROOT_DRIVER_PROFILE,
            compiled_root_driver_metadata(&code, &symbols),
            root_driver_source_digest(source),
        ),
        _ => panic!("unknown artifact context"),
    };
    let metadata = metadata.map_err(|error| format!("metadata: {error:?}"))?;
    let digest = digest.map_err(|error| format!("source-binding: {error:?}"))?;
    Ok(envelope(wire_profile, digest, &code, &symbols, &metadata))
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

struct Probe {
    outcome: DeliveryOutcome,
    mapped_artifact: Option<[u8; 32]>,
    diagnostic: Option<[Option<String>; 3]>,
}

fn run() -> Result<Probe, String> {
    let args: Vec<_> = env::args().skip(1).collect();
    let [operation, harness_path, subject_path, includes] = args.as_slice() else {
        panic!("expected OPERATION HARNESS SUBJECT INCLUDES");
    };
    let (profile, operation) = if let Some(operation) = operation.strip_prefix("rooted-") {
        (Profile::Rooted, operation)
    } else {
        (Profile::Combined, operation.as_str())
    };
    let subject = match operation {
        "assertion-control" => ASSERTION_CONTROL.into(),
        "diagnostic-function-control" => "new Function();".into(),
        "diagnostic-host-control" => "$262;".into(),
        "diagnostic-locked-map-control" => "WeakMap.prototype.set = null;".into(),
        "diagnostic-locked-set-control" => "WeakSet.prototype.add = null;".into(),
        "diagnostic-symbol-control" => "new WeakMap().set(Symbol(), 1);".into(),
        "subject" | "no-grant" | "diagnostic" | "driver-shape-control" => {
            fs::read_to_string(subject_path).unwrap()
        }
        _ => panic!("unknown operation: {operation}"),
    };
    let source: Vec<_> = subject.encode_utf16().collect();
    let wire = artifact(&source, MAPPED_SCRIPT_CONTEXT, profile)
        .map_err(|error| format!("subject-{error}"))?;
    let mapped_binding = binding(&source, &wire, MAPPED_SCRIPT_CONTEXT);
    let artifact_id = mapped_binding.artifact_id;
    let grant = ChildGrant {
        child: if operation == "no-grant" { 2 } else { 1 },
        artifact_id,
    };
    let mut budget = ColdVerificationBudget::default();
    let input = ChildCatalogArtifact {
        wire: &wire,
        binding: mapped_binding,
    };
    let new_catalog = match profile {
        Profile::Combined => NativeChildCatalog::new_combined_versioned_with_budget,
        Profile::Rooted => NativeChildCatalog::new_versioned_with_budget,
    };
    let catalog = new_catalog(ChildCatalogVersion::V2, &[input], &[grant], &mut budget)
        .map_err(|error| format!("catalog: {error:?}"))?;
    assert_eq!(catalog.has_combined_profile(), profile == Profile::Combined);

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
    // A strict comparison provides the original true option within the
    // narrower driver instruction grammar.
    let options = if profile == Profile::Rooted && operation != "driver-shape-control" {
        "1 === 1"
    } else {
        "true"
    };
    let root = format!(
        "globalThis.child = new Compartment({{ __options__: {options}, globals: {{ {helpers} }} }});"
    );
    let creation = deliver(&mut vm, &mut budget, &catalog, &root, profile)
        .map_err(|error| format!("child-setup: {error}"))?;
    if creation.completion != DeliveryCompletion::Return {
        return Err(format!("child-setup: {creation:?}"));
    }
    let classifier = if operation == "no-grant" {
        "error.name === 'EvalError' && error.message === 'source not admitted' ? 3 : 4"
    } else {
        "error.constructor === Test262Error ? 2 : 4"
    };
    let diagnose = operation.starts_with("diagnostic");
    let describe = if diagnose {
        " globalThis.mappedConstructor = error.constructor.name; globalThis.mappedName = error.name; globalThis.mappedMessage = error.message;"
    } else {
        ""
    };
    let root = match profile {
        Profile::Combined => format!(
            "let status = 1; try {{ child.evaluate(mappedSource); }} catch (error) {{ status = {classifier};{describe} }} emit(new Uint8Array([status]));"
        ),
        Profile::Rooted => format!(
            "const status = new Uint8Array(1); status[0] = 1; try {{ child.evaluate(mappedSource); }} catch (error) {{ status[0] = {classifier};{describe} }} emit(status);"
        ),
    };
    let outcome = deliver(&mut vm, &mut budget, &catalog, &root, profile)?;
    if outcome.completion != DeliveryCompletion::Return {
        return Err(format!("driver-completion: {outcome:?}"));
    }
    Ok(Probe {
        outcome,
        mapped_artifact: (profile == Profile::Rooted).then_some(artifact_id),
        diagnostic: diagnose.then(|| {
            ["mappedConstructor", "mappedName", "mappedMessage"].map(|name| vm.global_string(name))
        }),
    })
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
    profile: Profile,
) -> Result<DeliveryOutcome, String> {
    let root: Vec<_> = source.encode_utf16().collect();
    let wire = artifact(&root, TRUSTED_SCRIPT_CONTEXT, profile)
        .map_err(|error| format!("driver-{error}"))?;
    let binding = binding(&root, &wire, TRUSTED_SCRIPT_CONTEXT);
    let outcome = match profile {
        Profile::Combined => {
            let verified = budget
                .verify_combined_script(&wire)
                .map_err(|error| format!("driver-verifier: {error:?}"))?;
            let authorized = verified
                .authorize_root(&binding, &root)
                .map_err(|error| format!("driver-binding: {error:?}"))?;
            authorized.run_child_delivery_controlled(
                vm,
                LIMITS,
                DeliveryControl {
                    max_dispatches: Some(DISPATCH_LIMIT as u64),
                    ..DeliveryControl::default()
                },
                Rc::clone(catalog),
            )
        }
        Profile::Rooted => {
            let verified = budget
                .verify_root_driver(&wire)
                .map_err(|error| format!("driver-verifier: {error:?}"))?;
            let authorized = verified
                .authorize_root(&binding, &root)
                .map_err(|error| format!("driver-binding: {error:?}"))?;
            authorized.run_child_delivery(vm, LIMITS, Rc::clone(catalog))
        }
    };
    let outcome = outcome.map_err(|error| format!("delivery: {error:?}"))?;
    assert!(outcome.dispatched < DISPATCH_LIMIT as u64);
    Ok(outcome)
}

fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::new(), |mut text, byte| {
        write!(text, "{byte:02x}").unwrap();
        text
    })
}

fn main() {
    match run() {
        Ok(Probe {
            outcome,
            mapped_artifact,
            diagnostic,
        }) => {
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
            print!(
                "{verdict}\t{}\t{}\t{}\t{}\t-",
                outcome.receipt.raw, outcome.receipt.whole, outcome.dispatched, outcome.gross_raw
            );
            if let Some(artifact_id) = mapped_artifact {
                print!("\t{}", hex(&artifact_id));
            }
            if let Some(text) = diagnostic {
                for field in text {
                    let value = field.map_or_else(|| "-".into(), |s| hex(s.as_bytes()));
                    print!("\t{value}");
                }
            }
            println!();
        }
        Err(error) => {
            let (stage, diagnostic) = error.split_once(": ").unwrap();
            println!("{stage}\t-\t-\t-\t-\t{diagnostic}");
        }
    }
}
