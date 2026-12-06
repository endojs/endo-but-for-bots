//! Offline producer for the native rooted closure restart trial.
#![forbid(unsafe_code)]

use std::env;
use std::ffi::OsString;
use std::path::Path;
use std::process::ExitCode;

use ironhorse_compile::aot_producer::{envelope, print_binding, publish, read_source};
use ironhorse_compile::{compile_atoms_goal, compile_atoms_units_with_meter, Goal, ParseMeter};
use ironhorse_vm::aot::{
    compiled_rooted_metadata, rooted_source_digest, VerifiedRootedScript, ROOTED_PROFILE,
    TRUSTED_SCRIPT_CONTEXT,
};

fn run(args: &[OsString]) -> Result<(), String> {
    const USAGE: &str = "usage: ih_aot_rooted_compile INPUT.utf16le OUTPUT.aot\n       ih_aot_rooted_compile --boot code|symbols OUTPUT";
    if let [mode, atom, output] = args {
        if mode == "--boot" {
            let (code, symbols) = compile_atoms_goal("lockdown();", Goal::Script, true)
                .map_err(|err| format!("locked native delivery boot rejected: {err}"))?;
            let bytes = match atom.to_str() {
                Some("code") => code,
                Some("symbols") => symbols,
                _ => return Err(USAGE.to_owned()),
            };
            publish(Path::new(output), &bytes)?;
            return Ok(());
        }
    }
    let [source, destination] = args else {
        return Err(USAGE.to_owned());
    };
    let source = read_source(Path::new(source))?;
    let (code, symbols) =
        compile_atoms_units_with_meter(&source, Goal::Script, true, ParseMeter::new())
            .map_err(|err| format!("strict Script rejected: {err}"))?;
    let metadata = compiled_rooted_metadata(&code, &symbols)
        .map_err(|err| format!("rooted profile rejected compiler output: {err:?}"))?;
    let source_digest =
        rooted_source_digest(&source).map_err(|err| format!("source rejected: {err:?}"))?;
    let wire = envelope(ROOTED_PROFILE, source_digest, &code, &symbols, &metadata);
    VerifiedRootedScript::verify(&wire)
        .map_err(|err| format!("rooted profile rejected artifact: {err:?}"))?;
    publish(Path::new(destination), &wire)?;
    print_binding("IH-AOT-ROOTED-1", TRUSTED_SCRIPT_CONTEXT, &source, &wire);
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("ih_aot_rooted_compile: {err}");
            ExitCode::FAILURE
        }
    }
}
