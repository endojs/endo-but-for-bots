//! Read-only process protocol for the standalone literal admission corpus.
#![forbid(unsafe_code)]

use std::ffi::OsString;
use std::fs::File;
use std::io::Read;
use std::path::Path;

use ironhorse_vm::aot::{
    MappingRequest, Refusal, SourceBinding, VerifiedLiteral, MAX_ARTIFACT_BYTES, MAX_GRANTS,
    MAX_SOURCE_UNITS,
};
use ironhorse_vm::sha256;

// The host provides a regular file. Opening paths to special files is outside
// this process protocol, including a named pipe that can block on open.
fn read_wire(path: &Path) -> Result<Vec<u8>, Refusal> {
    let mut file = File::open(path).map_err(|_| Refusal::Malformed)?;
    let metadata = file.metadata().map_err(|_| Refusal::Malformed)?;
    if !metadata.is_file() {
        return Err(Refusal::Malformed);
    }
    if metadata.len() > MAX_ARTIFACT_BYTES as u64 {
        return Err(Refusal::Limit);
    }
    let mut wire = vec![0; metadata.len() as usize];
    file.read_exact(&mut wire).map_err(|_| Refusal::Malformed)?;
    if file.read(&mut [0]).map_err(|_| Refusal::Malformed)? != 0 {
        return Err(if wire.len() == MAX_ARTIFACT_BYTES {
            Refusal::Limit
        } else {
            Refusal::Malformed
        });
    }
    Ok(wire)
}

fn hex_byte(pair: &[u8]) -> Result<u8, Refusal> {
    let high = char::from(pair[0]).to_digit(16).ok_or(Refusal::Malformed)?;
    let low = char::from(pair[1]).to_digit(16).ok_or(Refusal::Malformed)?;
    Ok(((high << 4) | low) as u8)
}

fn digest(hex: &str) -> Result<[u8; 32], Refusal> {
    if hex.len() != 64 {
        return Err(Refusal::Malformed);
    }
    let mut digest = [0; 32];
    for (byte, pair) in digest.iter_mut().zip(hex.as_bytes().chunks_exact(2)) {
        *byte = hex_byte(pair)?;
    }
    Ok(digest)
}

fn source(hex: &str) -> Result<Vec<u16>, Refusal> {
    if hex.len() > MAX_SOURCE_UNITS * 4 {
        return Err(Refusal::Limit);
    }
    if !hex.len().is_multiple_of(4) {
        return Err(Refusal::Malformed);
    }
    hex.as_bytes()
        .chunks_exact(4)
        .map(|unit| {
            Ok(u16::from_le_bytes([
                hex_byte(&unit[..2])?,
                hex_byte(&unit[2..])?,
            ]))
        })
        .collect()
}

fn decimal<T: std::str::FromStr>(arg: &str) -> Result<T, Refusal> {
    if arg.is_empty() || !arg.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(Refusal::Malformed);
    }
    arg.parse().map_err(|_| Refusal::Malformed)
}

fn authorize(artifact: &VerifiedLiteral<'_>, args: &[&str]) -> Result<(), Refusal> {
    let [binding_sha, binding_context, binding_entry, binding_source, targets, context, entry, target, request_source] =
        args
    else {
        return Err(Refusal::Malformed);
    };

    let request_source = source(request_source)?;
    let request = MappingRequest {
        context: decimal(context)?,
        entry: decimal(entry)?,
        target: decimal(target)?,
        source: &request_source,
    };

    let mut grants = Vec::new();
    if !targets.is_empty() {
        let items = targets.split(',');
        if items.clone().count() > MAX_GRANTS {
            return Err(Refusal::Limit);
        }
        for item in items {
            grants.push(decimal(item)?);
        }
    }

    if [binding_sha, binding_context, binding_entry, binding_source]
        .into_iter()
        .all(|arg| *arg == "-")
    {
        return artifact.authorize_mapping(None, &grants, &request);
    }

    let exact_source = source(binding_source)?;
    let binding = SourceBinding {
        artifact_id: digest(binding_sha)?,
        context: decimal(binding_context)?,
        entry: decimal(binding_entry)?,
        source: &exact_source,
    };
    artifact.authorize_mapping(Some(&binding), &grants, &request)
}

fn run(args: &[OsString]) -> Result<(), Refusal> {
    let (file, map) = match args {
        [command, file] if command == "admit" => (file, None),
        [command, file, map @ ..] if command == "map" && map.len() == 9 => (file, Some(map)),
        _ => return Err(Refusal::Malformed),
    };
    let wire = read_wire(Path::new(file))?;
    let artifact = VerifiedLiteral::verify(&wire)?;
    if let Some(map) = map {
        let args = map
            .iter()
            .map(|arg| arg.to_str().ok_or(Refusal::Malformed))
            .collect::<Result<Vec<_>, _>>()?;
        authorize(&artifact, &args)?;
    }

    let outcome = artifact.run();
    // A failure after dispatch is an engine fault, never an admission refusal.
    assert!(
        outcome.completed,
        "verified literal halted: {:?}",
        outcome.halt
    );
    let result: i8 = outcome.result.parse().expect("verified literal returns i8");
    if map.is_none() {
        let canonical = sha256::hex(artifact.artifact_id());
        println!(
            "{{\"verdict\":\"ok\",\"executed\":true,\"result\":{result},\"canonical_sha256\":\"{canonical}\"}}"
        );
    } else {
        println!("{{\"verdict\":\"ok\",\"executed\":true,\"result\":{result}}}");
    }
    Ok(())
}

fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if let Err(error) = run(&args) {
        let verdict = match error {
            Refusal::Incompatible => "incompatible",
            Refusal::Malformed => "malformed",
            Refusal::Limit => "limit",
            Refusal::Authority => "authority",
        };
        println!("{{\"verdict\":\"{verdict}\",\"executed\":false}}");
    }
}
