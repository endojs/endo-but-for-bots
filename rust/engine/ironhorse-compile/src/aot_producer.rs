//! Shared host-side framing for the disposable offline artifact producers.

use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;
use std::process;

use ironhorse_meter::sha256::{hex, Sha256};

const MAX_SOURCE_UNITS: usize = 4096;
const MAX_SOURCE_BYTES: usize = MAX_SOURCE_UNITS * 2;

/// Read exact UTF-16LE code units with the trial source-size cap.
pub fn read_source(path: &Path) -> Result<Vec<u16>, &'static str> {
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

/// Assemble the canonical envelope from compiled atoms and derived metadata.
pub fn envelope(
    profile: u16,
    source_digest: [u8; 32],
    code: &[u8],
    symbols: &[u8],
    metadata: &[u8],
) -> Vec<u8> {
    let mut wire = b"IHAOT001".to_vec();
    for value in [1u16, profile, 1, 0] {
        wire.extend(value.to_le_bytes());
    }
    for value in [
        0u32,
        code.len() as u32,
        symbols.len() as u32,
        metadata.len() as u32,
    ] {
        wire.extend(value.to_le_bytes());
    }
    wire.extend(source_digest);
    wire.extend_from_slice(code);
    wire.extend_from_slice(symbols);
    wire.extend_from_slice(metadata);
    wire
}

/// Publish a new artifact without overwriting a prior destination.
pub fn publish(destination: &Path, wire: &[u8]) -> Result<(), &'static str> {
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

/// Print the trusted catalog binding emitted by either offline producer.
pub fn print_binding(profile_name: &str, context: u16, source: &[u16], wire: &[u8]) {
    let mut artifact_digest = Sha256::new();
    artifact_digest.update(wire);
    let artifact_id = hex(&artifact_digest.finalize());
    let mut source_hex = String::with_capacity(source.len() * 4);
    for unit in source {
        let [low, high] = unit.to_le_bytes();
        write!(source_hex, "{low:02x}{high:02x}").expect("writing to String is infallible");
    }
    println!(
        "{{\"context\":{context},\"source_utf16le_hex\":\"{source_hex}\",\"artifact_sha256\":\"{artifact_id}\",\"entry\":0,\"verifier_profile\":\"{profile_name}\"}}"
    );
}
