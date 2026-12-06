//! Offline producer for the disposable IH-AOT-CLOSURE-1 trusted Script packet.
#![forbid(unsafe_code)]

use std::env;
use std::path::Path;
use std::process::ExitCode;

use ironhorse_compile::aot_producer::{envelope, print_binding, publish, read_source};
use ironhorse_compile::{compile_atoms_units_with_meter, Goal, ParseMeter};
use ironhorse_vm::aot::{
    closure_source_digest, compiled_closure_metadata, VerifiedClosureScript, CLOSURE_PROFILE,
    TRUSTED_SCRIPT_CONTEXT,
};

fn run() -> Result<(), String> {
    const USAGE: &str = "usage: ih_aot_closure_compile INPUT.utf16le OUTPUT.aot";
    let mut args = env::args_os().skip(1);
    let source = args.next().ok_or(USAGE)?;
    let destination = args.next().ok_or(USAGE)?;
    if args.next().is_some() {
        return Err(USAGE.to_owned());
    }

    let source = read_source(Path::new(&source))?;
    let (code, symbols) =
        compile_atoms_units_with_meter(&source, Goal::Script, true, ParseMeter::new())
            .map_err(|err| format!("strict Script rejected: {err}"))?;
    let metadata = compiled_closure_metadata(&code, &symbols)
        .map_err(|err| format!("closure profile rejected compiler output: {err:?}"))?;
    let source_digest =
        closure_source_digest(&source).map_err(|err| format!("source rejected: {err:?}"))?;
    let wire = envelope(CLOSURE_PROFILE, source_digest, &code, &symbols, &metadata);
    VerifiedClosureScript::verify(&wire)
        .map_err(|err| format!("closure profile rejected artifact: {err:?}"))?;
    publish(Path::new(&destination), &wire)?;
    print_binding("IH-AOT-CLOSURE-1", TRUSTED_SCRIPT_CONTEXT, &source, &wire);
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("ih_aot_closure_compile: {err}");
            ExitCode::FAILURE
        }
    }
}
