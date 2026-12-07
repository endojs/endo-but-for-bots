//! Offline producer for the native rooted closure restart trial.
#![forbid(unsafe_code)]

use std::env;
use std::ffi::OsString;
use std::path::Path;
use std::process::ExitCode;

use ironhorse_compile::aot_producer::{envelope, print_binding, publish, read_source};
use ironhorse_compile::{compile_atoms_goal, compile_atoms_units_with_meter, Goal, ParseMeter};
use ironhorse_vm::aot::{
    combined_root_throw_source_digest, combined_source_digest, compiled_combined_metadata,
    compiled_combined_root_throw_metadata, compiled_root_driver_metadata, compiled_rooted_metadata,
    mapped_script_source_digest, root_driver_source_digest, rooted_source_digest,
    VerifiedCombinedRootThrowScript, VerifiedCombinedScript, VerifiedRootDriver,
    VerifiedRootedScript, COMBINED_PROFILE, COMBINED_ROOT_THROW_PROFILE, MAPPED_SCRIPT_CONTEXT,
    ROOTED_PROFILE, ROOT_DRIVER_PROFILE, TRUSTED_SCRIPT_CONTEXT,
};

fn run(args: &[OsString]) -> Result<(), String> {
    const USAGE: &str = "usage: ih_aot_rooted_compile [--mapped|--driver|--combined-mapped|--combined-driver|--combined-root-throw] INPUT.utf16le OUTPUT.aot\n       ih_aot_rooted_compile --boot code|symbols OUTPUT";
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
    let (profile, context, source, destination) = match args {
        [source, destination] => (ROOTED_PROFILE, TRUSTED_SCRIPT_CONTEXT, source, destination),
        [mode, source, destination] if mode == "--mapped" => {
            (ROOTED_PROFILE, MAPPED_SCRIPT_CONTEXT, source, destination)
        }
        [mode, source, destination] if mode == "--driver" => (
            ROOT_DRIVER_PROFILE,
            TRUSTED_SCRIPT_CONTEXT,
            source,
            destination,
        ),
        [mode, source, destination] if mode == "--combined-mapped" => {
            (COMBINED_PROFILE, MAPPED_SCRIPT_CONTEXT, source, destination)
        }
        [mode, source, destination] if mode == "--combined-driver" => (
            COMBINED_PROFILE,
            TRUSTED_SCRIPT_CONTEXT,
            source,
            destination,
        ),
        [mode, source, destination] if mode == "--combined-root-throw" => (
            COMBINED_ROOT_THROW_PROFILE,
            TRUSTED_SCRIPT_CONTEXT,
            source,
            destination,
        ),
        _ => return Err(USAGE.to_owned()),
    };
    let source = read_source(Path::new(source))?;
    let (code, symbols) =
        compile_atoms_units_with_meter(&source, Goal::Script, true, ParseMeter::new())
            .map_err(|err| format!("strict Script rejected: {err}"))?;
    let (metadata, source_digest, label) = if profile == COMBINED_ROOT_THROW_PROFILE {
        (
            compiled_combined_root_throw_metadata(&code, &symbols),
            combined_root_throw_source_digest(&source),
            "IH-AOT-COMBINED-ROOT-THROW-1",
        )
    } else if profile == COMBINED_PROFILE {
        (
            compiled_combined_metadata(&code, &symbols),
            combined_source_digest(context, &source),
            "IH-AOT-COMBINED-1",
        )
    } else if profile == ROOT_DRIVER_PROFILE {
        (
            compiled_root_driver_metadata(&code, &symbols),
            root_driver_source_digest(&source),
            "IH-AOT-ROOT-DRIVER-1",
        )
    } else {
        let source_digest = if context == MAPPED_SCRIPT_CONTEXT {
            mapped_script_source_digest(&source)
        } else {
            rooted_source_digest(&source)
        };
        (
            compiled_rooted_metadata(&code, &symbols),
            source_digest,
            "IH-AOT-ROOTED-1",
        )
    };
    let diagnostic = if profile != ROOTED_PROFILE {
        label
    } else {
        "rooted profile"
    };
    let metadata =
        metadata.map_err(|err| format!("{diagnostic} rejected compiler output: {err:?}"))?;
    let digest = source_digest.map_err(|err| format!("source rejected: {err:?}"))?;
    let wire = envelope(profile, digest, &code, &symbols, &metadata);
    if profile == COMBINED_ROOT_THROW_PROFILE {
        VerifiedCombinedRootThrowScript::verify(&wire).map(|_| ())
    } else if profile == COMBINED_PROFILE {
        VerifiedCombinedScript::verify(&wire).map(|_| ())
    } else if profile == ROOT_DRIVER_PROFILE {
        VerifiedRootDriver::verify(&wire).map(|_| ())
    } else {
        VerifiedRootedScript::verify(&wire).map(|_| ())
    }
    .map_err(|err| format!("{diagnostic} rejected artifact: {err:?}"))?;
    publish(Path::new(destination), &wire)?;
    print_binding(label, context, &source, &wire);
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
