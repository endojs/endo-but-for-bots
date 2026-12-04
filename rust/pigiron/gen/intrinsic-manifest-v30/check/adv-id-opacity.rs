#![forbid(unsafe_code)]

use std::env::{self, temp_dir};
use std::fs::{create_dir, create_dir_all, remove_dir_all, write};
use std::path::{Path, PathBuf};
use std::process::{self, Command, Output};
use std::time::{SystemTime, UNIX_EPOCH};

const POSITIVE: &str = r#"#![forbid(unsafe_code)]
use pigiron_intrinsic_manifest_v30::Id;
pub fn observe(id: Id) -> &'static str {
    id.name()
}
"#;

const NEGATIVE: &str = r#"#![forbid(unsafe_code)]
use pigiron_intrinsic_manifest_v30::Id;
pub fn destructure(id: Id) {
    let Id(..) = id;
}
"#;

struct ProbeDirectory(PathBuf);

impl ProbeDirectory {
    fn create() -> Result<Self, &'static str> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| "unavailable clock for probe directory")?;
        let path = temp_dir().join(format!(
            "pigiron-id-opacity-{}-{}",
            process::id(),
            now.as_nanos()
        ));
        create_dir(&path).map_err(|_| "cannot create isolated probe directory")?;
        Ok(Self(path))
    }
}

impl Drop for ProbeDirectory {
    fn drop(&mut self) {
        let _ = remove_dir_all(&self.0);
    }
}

fn compile(root: &Path, release: &str, source: &str) -> Result<Output, &'static str> {
    write(root.join("src/lib.rs"), source).map_err(|_| "cannot write Rust probe")?;
    let mut command = Command::new("rustup");
    command
        .current_dir(root)
        .args([
            "run",
            release,
            "cargo",
            "check",
            "--offline",
            "--color=never",
            "--message-format=short",
            "--target-dir",
        ])
        .arg(root.join("target"));
    for (name, _) in env::vars_os() {
        let name_text = name.to_string_lossy();
        if name_text.starts_with("CARGO_") || name_text.starts_with("RUST") {
            command.env_remove(name);
        }
    }
    command.output().map_err(|_| "cannot run pinned Cargo")
}

// check: INTRINSIC-OBJENUM-ID-1
#[test]
fn downstream_rust_cannot_destructure_id() -> Result<(), &'static str> {
    let release = include_str!("../compiler.txt")
        .lines()
        .find_map(|line| line.strip_prefix("release: "))
        .ok_or("missing pinned compiler release")?;
    let root = ProbeDirectory::create()?;
    create_dir_all(root.0.join("src")).map_err(|_| "cannot create probe crate sources")?;
    let dependency = env!("CARGO_MANIFEST_DIR");
    // Rust Debug quotes paths like TOML basic strings for ordinary path characters.
    // Escape all control characters explicitly to avoid Rust-only escapes.
    let dependency = dependency.replace('\\', "\\\\").replace('"', "\\\"");
    if dependency.chars().any(char::is_control) {
        return Err("unsupported control character in manifest path");
    }
    write(
        root.0.join("Cargo.toml"),
        format!(
            r#"[package]
name = "pigiron-id-opacity-probe"
version = "0.0.0"
edition = "2024"

[workspace]

[dependencies]
pigiron-intrinsic-manifest-v30 = {{ path = "{dependency}" }}
"#,
        ),
    )
    .map_err(|_| "cannot write probe Cargo manifest")?;

    let positive = compile(&root.0, release, POSITIVE)?;
    if !positive.status.success() {
        eprintln!("{}", String::from_utf8_lossy(&positive.stderr));
        return Err("documented Id API failed to compile");
    }
    let negative = compile(&root.0, release, NEGATIVE)?;
    if negative.status.success() {
        return Err("specgraph assertion");
    }
    let diagnostics = String::from_utf8_lossy(&negative.stderr);
    let mut errors = diagnostics.lines().filter(|line| line.contains(": error"));
    if negative.status.code() == Some(101)
        && errors
            .next()
            .is_some_and(|line| line.starts_with("src/lib.rs:4:9: error[E0532]:"))
        && errors.next().is_none()
    {
        return Ok(());
    }
    eprintln!("{diagnostics}");
    Err("unexpected Cargo diagnostic for Id pattern")
}
