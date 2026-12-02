Port accepted tests into `check/adv-<topic>.rs`, with lowercase letters, digits,
hyphens or underscores in the topic. Keep `check/checks.rs` intact.
Each adversarial file is a separate Cargo integration-test target. Begin each with
`#![forbid(unsafe_code)]` and import the unit through its public crate interface.
Use the same test citation and verdict convention as the check-writer addendum.
Keep the handed-over assertions, inputs and expectations. Run
`specgraph check <unit> --allow-unlocked-changes` to execute all check files under the
workflow timeout. The report identifies each adversarial test by file and target-qualified
test name. Include both in the hole record.

A bounded wide-domain check that needs optimization may use an `adv-wide-<topic>.rs`
filename. It keeps the supplied assertions and full iteration range. The checker
uses opt-level 2, disables debug assertions, and keeps integer overflow checks enabled.
