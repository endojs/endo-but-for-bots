"""Extend the retained mapped weak fixture with the disposable profile selector."""
from pathlib import Path
import sys

source = Path(sys.argv[1]).read_text()


def edit(old, new):
    global source
    assert source.count(old) == 1, old
    source = source.replace(old, new)


edit("        combined_source_digest,", """        boolean_type_trial_source_digest, compiled_boolean_type_trial_metadata,
        BOOLEAN_TYPE_TRIAL_PROFILE, combined_source_digest,""")
edit("    Rooted,\n}", "    Rooted,\n    BooleanType,\n}")
edit("        _ => panic!(\"unknown artifact context\"),", """        (Profile::BooleanType, MAPPED_SCRIPT_CONTEXT) => (
            BOOLEAN_TYPE_TRIAL_PROFILE,
            compiled_boolean_type_trial_metadata(&code, &symbols),
            boolean_type_trial_source_digest(source),
        ),
        _ => panic!("unknown artifact context"),""")
edit("fn run() -> Result<Probe, String> {", """enum Run {
    Delivery(Probe),
    Admission([u8; 32]),
}

fn run() -> Result<Run, String> {""")
edit('    let (profile, operation) = if let Some(operation) = operation.strip_prefix("rooted-") {',
     '''    let (profile, operation) = if let Some(operation) = operation.strip_prefix("boolean-type-") {
        (Profile::BooleanType, operation)
    } else if let Some(operation) = operation.strip_prefix("rooted-") {''')
edit('        "assertion-control" => ASSERTION_CONTROL.into(),', '''        "assertion-control" => ASSERTION_CONTROL.into(),
        "value-control" => concat!(
            "const flag = false; assert.sameValue(flag, 0 === 1);",
            "assert.sameValue(!flag, true); assert.sameValue(!1, false);",
            "assert.sameValue(typeof flag, 'boolean');",
            "assert.sameValue(typeof missingTrialBinding, 'undefined');",
            "assert.sameValue(typeof WeakMap, 'function');",
        ).into(),''')
edit('        "subject" | "no-grant" | "diagnostic" | "driver-shape-control" => {',
     '        "subject" | "admission" | "no-grant" | "diagnostic" | "driver-shape-control" => {')
a = source.index("    let new_catalog = match profile")
b = source.index("\n\n    if harness_path", a)
source = source[:a] + '''    let inputs = &[input];
    let grants = &[grant];
    let version = ChildCatalogVersion::V2;
    let catalog = match profile {
        Profile::Combined => NativeChildCatalog::new_combined_versioned_with_budget(
            version, inputs, grants, &mut budget,
        ),
        Profile::Rooted => NativeChildCatalog::new_versioned_with_budget(
            version, inputs, grants, &mut budget,
        ),
        Profile::BooleanType => NativeChildCatalog::new_boolean_type_trial_with_budget(
            inputs, grants, &mut budget,
        ),
    }
    .map_err(|error| format!("catalog: {error:?}"))?;
    assert_eq!(catalog.has_combined_profile(), profile != Profile::Rooted);
    if profile == Profile::BooleanType {
        // Historical reader behavior on a different compatibility tuple.
        assert!(matches!(
            ironhorse_vm::aot::VerifiedCombinedScript::verify(&wire),
            Err(ironhorse_vm::aot::Refusal::Incompatible)
        ));
    }
    if operation == "admission" {
        return Ok(Run::Admission(artifact_id));
    }''' + source[b:]
edit("        Profile::Combined => format!(", "        Profile::Combined | Profile::BooleanType => format!(")
edit("\n    Ok(Probe {", "\n    Ok(Run::Delivery(Probe {")
edit("    })\n}\n\nfn run_trusted_setup", "    }))\n}\n\nfn run_trusted_setup")
edit("mapped_artifact: (profile == Profile::Rooted).then_some(artifact_id),",
     "mapped_artifact: (profile != Profile::Combined).then_some(artifact_id),")
edit("    let wire = artifact(&root, TRUSTED_SCRIPT_CONTEXT, profile)", """    let root_profile = if profile == Profile::BooleanType { Profile::Combined } else { profile };
    let wire = artifact(&root, TRUSTED_SCRIPT_CONTEXT, root_profile)""")
edit("    let outcome = match profile {\n        Profile::Combined => {", """    let outcome = match profile {
        Profile::Combined | Profile::BooleanType => {""")
edit("        Ok(Probe {", "        Ok(Run::Admission(id)) => println!(\"admitted\\t{}\", hex(&id)),\n        Ok(Run::Delivery(Probe {")
edit("            diagnostic,\n        }) => {", "            diagnostic,\n        })) => {")
edit("use std::{env, fs, rc::Rc};", "use std::{env, fs, path::PathBuf, rc::Rc};")
edit("fn run() -> Result<Run, String> {", """fn save(name: &str, bytes: &[u8]) {
    if let Some(directory) = env::var_os("IH_BOOLEAN_TYPE_PACKET") {
        fs::write(PathBuf::from(directory).join(name), bytes).unwrap();
    }
}

fn save_source(name: &str, units: &[u16]) {
    if env::var_os("IH_BOOLEAN_TYPE_PACKET").is_some() {
        let bytes: Vec<_> = units.iter().flat_map(|unit| unit.to_le_bytes()).collect();
        save(name, &bytes);
    }
}

fn run() -> Result<Run, String> {""")
edit("    let inputs = &[input];", """    if env::var_os("IH_BOOLEAN_TYPE_PACKET").is_some() {
        assert!(profile == Profile::BooleanType && operation != "admission");
        save("mapped.aot", &wire);
        save_source("mapped.units", &source);
        save("child", &[grant.child.try_into().unwrap()]);
    }
    let inputs = &[input];""")
edit('run_trusted_setup(&mut vm, &harness)', 'run_trusted_setup(&mut vm, &harness, "harness")')
edit('run_trusted_setup(&mut vm, &preload)', 'run_trusted_setup(&mut vm, &preload, "preload")')
edit('let creation = deliver(&mut vm, &mut budget, &catalog, &root, profile)',
     'let creation = deliver(&mut vm, &mut budget, &catalog, &root, profile, "create")')
edit('let outcome = deliver(&mut vm, &mut budget, &catalog, &root, profile)?;',
     'let outcome = deliver(&mut vm, &mut budget, &catalog, &root, profile, "evaluate")?;')
edit("fn run_trusted_setup(vm: &mut Interp, source: &str) -> Result<(), String> {",
     "fn run_trusted_setup(vm: &mut Interp, source: &str, stage: &str) -> Result<(), String> {")
edit('    let code = vm\n        .relink_native_delivery(&code, &parse_symbols(&symbols))',
     '''    save(&format!("{stage}.code"), &code);
    save(&format!("{stage}.symbols"), &symbols);
    let code = vm
        .relink_native_delivery(&code, &parse_symbols(&symbols))''')
edit('    profile: Profile,\n) -> Result<DeliveryOutcome, String> {',
     '    profile: Profile,\n    stage: &str,\n) -> Result<DeliveryOutcome, String> {')
edit("    let binding = binding(&root, &wire, TRUSTED_SCRIPT_CONTEXT);",
     """    save(&format!("{stage}.aot"), &wire);
    save_source(&format!("{stage}.units"), &root);
    let binding = binding(&root, &wire, TRUSTED_SCRIPT_CONTEXT);""")
Path(sys.argv[2]).write_text(source)
