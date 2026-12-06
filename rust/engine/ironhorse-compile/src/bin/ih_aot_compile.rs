//! Offline producer for the disposable IH-AOT-TRIAL-1 literal packet.
//!
//! Usage: `ih_aot_compile 1|2 INPUT.utf16le OUTPUT.aot`.
//! Input is raw UTF-16LE, with any BOM retained as a source code unit.
//! Context 1 is a compartment Script and context 2 is a trusted native Script.
//! The supported grammar consists of strict Scripts that the compiler lowers
//! to BEGIN_STRICT 0, INTEGER_1 with a signed byte, SET_RESULT, RETURN,
//! with no symbol names. Different source spellings retain distinct digests.
//! Success creates a new destination and emits one JSON source binding on stdout.

#![forbid(unsafe_code)]

use std::env;
use std::path::Path;
use std::process::ExitCode;

use ironhorse_compile::aot_producer::{envelope, print_binding, publish, read_source};
use ironhorse_compile::opcodes::{
    XS_CODE_BEGIN_STRICT, XS_CODE_INTEGER_1, XS_CODE_RETURN, XS_CODE_SET_RESULT,
};
use ironhorse_compile::{compile_atoms_units_with_meter, Goal, ParseMeter};
use ironhorse_meter::sha256::Sha256;

const PROFILE: u16 = 1;
const SCRIPT: u16 = 1;
const BEGIN_STRICT: u8 = XS_CODE_BEGIN_STRICT as u8;
const INTEGER_1: u8 = XS_CODE_INTEGER_1 as u8;
const SET_RESULT: u8 = XS_CODE_SET_RESULT as u8;
const RETURN: u8 = XS_CODE_RETURN as u8;

fn artifact(context: u16, source: &[u16]) -> Result<Vec<u8>, String> {
    let (code, symbols) =
        compile_atoms_units_with_meter(source, Goal::Script, true, ParseMeter::new())
            .map_err(|err| format!("strict Script rejected: {err}"))?;
    if !matches!(
        code.as_slice(),
        [BEGIN_STRICT, 0, INTEGER_1, _, SET_RESULT, RETURN]
    ) || symbols != 1u16.to_le_bytes()
    {
        return Err("unsupported strict Script lowering".to_owned());
    }

    let mut source_digest = Sha256::new();
    source_digest.update(b"IH-AOT-TRIAL-SOURCE\0");
    for value in [PROFILE, SCRIPT, context] {
        source_digest.update(&value.to_le_bytes());
    }
    source_digest.update(&(source.len() as u32).to_le_bytes());
    for unit in source {
        source_digest.update(&unit.to_le_bytes());
    }

    let code_len = code.len() as u32;
    let mut metadata = Vec::new();
    for count in [1u16, 0, 0, 0] {
        metadata.extend(count.to_le_bytes());
    }
    metadata.extend(0u32.to_le_bytes());
    metadata.extend(code_len.to_le_bytes());
    // Root parent, locals, captures, maximum operands, first capture, first handler.
    for value in [u16::MAX, 0, 0, 1, 0, 0] {
        metadata.extend(value.to_le_bytes());
    }

    Ok(envelope(
        PROFILE,
        source_digest.finalize(),
        &code,
        &symbols,
        &metadata,
    ))
}

fn run() -> Result<(), String> {
    const USAGE: &str = "usage: ih_aot_compile 1|2 INPUT.utf16le OUTPUT.aot";
    let mut args = env::args_os().skip(1);
    let context = args.next().ok_or(USAGE)?;
    let source = args.next().ok_or(USAGE)?;
    let destination = args.next().ok_or(USAGE)?;
    if args.next().is_some() {
        return Err(USAGE.to_owned());
    }
    let context = match context.to_str() {
        Some("1") => 1,
        Some("2") => 2,
        _ => return Err("context must be 1 or 2".to_owned()),
    };
    let source = read_source(Path::new(&source))?;
    let wire = artifact(context, &source)?;
    publish(Path::new(&destination), &wire)?;
    print_binding("IH-AOT-TRIAL-1", context, &source, &wire);
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("ih_aot_compile: {err}");
            ExitCode::FAILURE
        }
    }
}
