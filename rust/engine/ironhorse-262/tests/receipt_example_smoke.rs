//! Smoke test for `examples/receipt.rs`: build the example, run it on a
//! trivial script, and check that it prints the metered receipt.
//!
//! Cargo exposes no `CARGO_BIN_EXE_*` for examples, so this test asks Cargo to
//! build the example (a no-op when `cargo test` already built it) and runs the
//! binary from the same profile directory as this test.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

struct Fixture(PathBuf);

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// `target/<profile>/examples/receipt`, built if absent.
fn receipt_example() -> PathBuf {
    // This test runs as `target/<profile>/deps/receipt_example_smoke-<hash>`.
    let profile_dir = std::env::current_exe()
        .expect("current exe")
        .parent()
        .and_then(|deps| deps.parent())
        .expect("profile directory")
        .to_path_buf();
    let exe = profile_dir
        .join("examples")
        .join(format!("receipt{}", std::env::consts::EXE_SUFFIX));
    if !exe.exists() {
        let mut build = Command::new(env!("CARGO"));
        build
            .args([
                "build",
                "--locked",
                "-p",
                "ironhorse-262",
                "--example",
                "receipt",
            ])
            .current_dir(env!("CARGO_MANIFEST_DIR"));
        if !cfg!(debug_assertions) {
            build.arg("--release");
        }
        let status = build.status().expect("run cargo build");
        assert!(status.success(), "cargo build --example receipt failed");
    }
    exe
}

#[test]
fn receipt_example_prints_the_metered_receipt() {
    let fixture = Fixture(
        std::env::temp_dir().join(format!("ironhorse-receipt-smoke-{}", std::process::id())),
    );
    fs::create_dir(&fixture.0).unwrap();
    let source = fixture.0.join("two.js");
    fs::write(&source, "var x=1+1; x;").unwrap();

    let output = Command::new(receipt_example())
        .arg(&source)
        .output()
        .expect("run receipt example");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "receipt exited {:?}\nstdout:\n{stdout}\nstderr:\n{}",
        output.status,
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(stdout.contains("computrons="), "stdout:\n{stdout}");
    assert!(stdout.contains("result=\"2\""), "stdout:\n{stdout}");
    assert!(stdout.contains("completed=true"), "stdout:\n{stdout}");
}
