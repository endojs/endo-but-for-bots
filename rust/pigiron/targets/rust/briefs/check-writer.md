Write only `gen/<unit>/check/checks.rs`. Start with `#![forbid(unsafe_code)]`.
Use the public contract of `pigiron_<unit>`, translating hyphens to underscores.
Give each check one unique top-level name in lowercase snake case.
Put `// check: ID, ID`, `#[test]`, and
`fn test_name() -> Result<(), &'static str> {` on three consecutive lines.
Return `Ok(())` for a passing verdict and `Err("specgraph assertion")` for a false
behavioral verdict. Report an unexpected helper failure separately. Every cited test must
run in the featureless Cargo profile. The target has no comparison-case format.
A porter merges accepted adversarial checks into the same Cargo integration test file.
If the role permits a direct Cargo run, set `CARGO_TARGET_DIR` to your private scratch
directory outside `gen/`.
