#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::process::Command;

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Result<Self, &'static str> {
        for attempt in 0..32 {
            let directory = std::env::temp_dir().join(format!(
                "pigiron-v6-wasi-identity-{}-{attempt}",
                std::process::id()
            ));
            match std::fs::create_dir(&directory) {
                Ok(()) => return Ok(Self(directory)),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(_) => return Err("could not create WASI bridge probe directory"),
            }
        }
        Err("could not allocate WASI bridge probe directory")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

// check: INTRINSIC-V6-HOST-1, INTRINSIC-V6-ID-1
#[test]
fn linked_wasi_identity_projection_requires_no_entropy() -> Result<(), &'static str> {
    let scratch = Scratch::new()?;
    let path = &scratch.0;
    std::fs::write(
        path.join("Cargo.toml"),
        format!(
            "[package]\nname = \"identity-probe\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\
             [[bin]]\nname = \"identity-probe\"\npath = \"main.rs\"\n\
             [dependencies]\npigiron-intrinsic-manifest-v6 = {{ path = {:?} }}\n",
            env!("CARGO_MANIFEST_DIR"),
        ),
    )
    .map_err(|_| "could not write WASI bridge probe manifest")?;
    std::fs::write(
        path.join("main.rs"),
        r#"
#![forbid(unsafe_code)]

use pigiron_intrinsic_manifest_v6::{Id, intrinsic, objects};
use std::hint::black_box;

fn main() {
    let object = intrinsic(black_box("Object")).unwrap();
    let old = black_box(object.as_v5()).unwrap();
    assert_eq!(Id::from_v5(old), object);
    let method = intrinsic(black_box("Object.getOwnPropertyNames")).unwrap();
    assert!(black_box(method.as_v5()).is_none());
    for &id in black_box(objects()) {
        match black_box(id.as_v5()) {
            Some(old) => assert_eq!(Id::from_v5(black_box(old)), id),
            None => assert!(matches!(
                id.name(),
                "Object.getOwnPropertyNames" | "Object.getOwnPropertySymbols"
            )),
        }
    }
    println!("{{\"status\":\"pass\"}}");
}
"#,
    )
    .map_err(|_| "could not write WASI bridge probe source")?;
    let cargo = std::path::Path::new(env!("CARGO"));
    let build = Command::new(cargo)
        .args(["build", "--offline", "--target", "wasm32-wasip1"])
        .current_dir(path)
        .env("CARGO_TARGET_DIR", path.join("target"))
        .env("RUSTC", cargo.with_file_name("rustc"))
        .output()
        .map_err(|_| "could not launch Cargo for WASI bridge probe")?;
    if !build.status.success() {
        let _ = std::io::Write::write_all(&mut std::io::stderr(), &build.stderr);
        return Err("could not link WASI bridge probe");
    }
    let result = Command::new("node")
        .args([
            "--no-warnings",
            "--input-type=module",
            "--eval",
            r#"
import { readFileSync } from 'node:fs';
import { WASI } from 'node:wasi';

const module = new WebAssembly.Module(readFileSync(process.argv[1]));
if (WebAssembly.Module.imports(module).some(({ module, name }) =>
    module === 'wasi_snapshot_preview1' && name === 'random_get')) {
  process.exit(42);
}
const wasi = new WASI({ version: 'preview1', returnOnExit: true });
const { wasi_snapshot_preview1: { random_get, ...allowed } } = wasi.getImportObject();
const instance = new WebAssembly.Instance(module, { wasi_snapshot_preview1: allowed });
try {
  process.exit(wasi.start(instance) === 0 ? 0 : 42);
} catch (error) {
  if (!(error instanceof WebAssembly.RuntimeError)) throw error;
  process.exit(42);
}
"#,
        ])
        .arg(path.join("target/wasm32-wasip1/debug/identity-probe.wasm"))
        .output()
        .map_err(|_| "could not launch WASI bridge host")?;
    match result.status.code() {
        Some(0) => Ok(()),
        Some(42) => Err("specgraph assertion"),
        _ => {
            let _ = std::io::Write::write_all(&mut std::io::stderr(), &result.stderr);
            Err("could not execute WASI bridge probe")
        }
    }
}
