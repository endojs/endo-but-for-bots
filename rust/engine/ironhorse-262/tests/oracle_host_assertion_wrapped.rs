//! A Temporal case whose access to the missing global is wrapped in a harness
//! assertion is attributed to the oracle host, end to end.
//!
//! The pinned XS build has no `Temporal`. When a case reaches it inside
//! `assert.throws`, the harness turns the oracle's `ReferenceError` into a
//! `Test262Error: ... but got a ReferenceError`, which no longer names the
//! global. The runner attributes it through the case's declared `features`
//! and the global probe, and files the row under the same
//! `oracle-host-missing-global:Temporal` skip as the unwrapped shape. Without
//! that, Iron Horse passing the case is reported as an over-acceptance.

use ironhorse_262::test262::locate_test262;
use ironhorse_262::xst::{run_files, Config};
use std::path::{Path, PathBuf};

/// The shape of upstream `built-ins/Temporal/Duration/compare/not-a-constructor.js`.
const CASE: &str = r#"/*---
description: Temporal.Duration.compare is not a constructor
includes: [isConstructor.js]
features: [Reflect.construct, Temporal]
---*/

assert.throws(TypeError, () => {
  new Temporal.Duration.compare();
}, "Calling as constructor");

assert.sameValue(isConstructor(Temporal.Duration.compare), false,
  "isConstructor(Temporal.Duration.compare)");
"#;

fn write_case(name: &str, source: &str) -> (PathBuf, PathBuf) {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("oracle-host-{name}"));
    let dir = root.join("built-ins/Temporal");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(format!("{name}.js"));
    std::fs::write(&file, source).unwrap();
    (root, file)
}

#[test]
fn an_assertion_wrapped_temporal_case_is_an_oracle_host_skip() {
    let Some((_, harness)) = locate_test262() else {
        eprintln!("test262 subset absent; skipping");
        return;
    };
    let (root, file) = write_case("not-a-constructor", CASE);
    let report = run_files(&Config::default(), &harness, &root, &[file]);
    assert_eq!(report.failures, Vec::<(String, String)>::new());
    assert_eq!(
        report
            .run_skips
            .get("oracle-host-missing-global:Temporal")
            .copied(),
        Some(1),
        "the case is attributed to the oracle host: {:?}",
        report.run_skips
    );

    // Without the declared feature, nothing names the missing global, and the
    // same source stays an over-acceptance failure.
    let (root, file) = write_case(
        "undeclared",
        &CASE.replace(
            "features: [Reflect.construct, Temporal]",
            "features: [Reflect.construct]",
        ),
    );
    let report = run_files(&Config::default(), &harness, &root, &[file]);
    assert_eq!(report.failures.len(), 1, "{:?}", report.failures);
    assert!(
        report.failures[0].1.contains("over-acceptance"),
        "{:?}",
        report.failures
    );
}
