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
use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;
use std::process::{self, ExitCode};

use ironhorse_compile::opcodes::{
    XS_CODE_BEGIN_STRICT, XS_CODE_INTEGER_1, XS_CODE_RETURN, XS_CODE_SET_RESULT,
};
use ironhorse_compile::{compile_atoms_units_with_meter, Goal, ParseMeter};
use ironhorse_meter::sha256::{hex, Sha256};

const VERSION: u16 = 1;
const PROFILE: u16 = 1;
const SCRIPT: u16 = 1;
const MAX_SOURCE_UNITS: usize = 4096;
const MAX_SOURCE_BYTES: usize = MAX_SOURCE_UNITS * 2;
const BEGIN_STRICT: u8 = XS_CODE_BEGIN_STRICT as u8;
const INTEGER_1: u8 = XS_CODE_INTEGER_1 as u8;
const SET_RESULT: u8 = XS_CODE_SET_RESULT as u8;
const RETURN: u8 = XS_CODE_RETURN as u8;

fn read_source(path: &Path) -> Result<Vec<u16>, &'static str> {
    let file = File::open(path).map_err(|_| "cannot open source")?;
    let mut source = Vec::with_capacity(MAX_SOURCE_BYTES + 1);
    file.take((MAX_SOURCE_BYTES + 1) as u64)
        .read_to_end(&mut source)
        .map_err(|_| "cannot read source")?;
    if source.len() > MAX_SOURCE_BYTES {
        return Err("source exceeds 4096 UTF-16 code units");
    }
    let units = source.chunks_exact(2);
    if !units.remainder().is_empty() {
        return Err("source must contain complete UTF-16LE code units");
    }
    Ok(units
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect())
}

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

    let mut wire = b"IHAOT001".to_vec();
    for value in [VERSION, PROFILE, SCRIPT, 0] {
        wire.extend(value.to_le_bytes());
    }
    for value in [0u32, code_len, symbols.len() as u32, metadata.len() as u32] {
        wire.extend(value.to_le_bytes());
    }
    wire.extend(source_digest.finalize());
    wire.extend(code);
    wire.extend(symbols);
    wire.extend(metadata);
    Ok(wire)
}

fn publish(destination: &Path, wire: &[u8]) -> Result<(), &'static str> {
    let mut scratch_name = destination.as_os_str().to_owned();
    scratch_name.push(format!(".ih-aot-{}.tmp", process::id()));
    let scratch = Path::new(&scratch_name);
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(scratch)
        .map_err(|_| "cannot create temporary artifact")?;
    let result = file
        .write_all(wire)
        .map_err(|_| "cannot write temporary artifact")
        .and_then(|()| {
            drop(file);
            fs::hard_link(scratch, destination).map_err(|_| "cannot publish new artifact")
        });
    let cleanup = fs::remove_file(scratch);
    result?;
    cleanup.map_err(|_| "artifact published but cannot remove temporary file")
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
    let mut artifact_digest = Sha256::new();
    artifact_digest.update(&wire);
    let artifact_id = hex(&artifact_digest.finalize());
    let mut source_hex = String::with_capacity(source.len() * 4);
    for unit in source {
        let [low, high] = unit.to_le_bytes();
        write!(source_hex, "{low:02x}{high:02x}").expect("writing to String is infallible");
    }
    println!(
        "{{\"context\":{context},\"source_utf16le_hex\":\"{source_hex}\",\"artifact_sha256\":\"{artifact_id}\",\"entry\":0,\"verifier_profile\":\"IH-AOT-TRIAL-1\"}}"
    );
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
