Declare `target: rust` for the unit and mark all relevant decisions with typed `affects:`
links. When the unit needs a generated Rust library, add its node ID to `depends:`.
Write the output of `rust-manifest <unit>` to `gen/<unit>/Cargo.toml`.
Generate and lock dependencies in graph order before stamping a consumer.
Record Rust 1.91.1's compiler identity with
`rustup run 1.91.1 rustc -vV | sed '/^host:/d'` in `compiler.txt`.
Write the output of `rust-lockfile <unit>` to `Cargo.lock` after the source exists.

Give the same reviewed contract, requirements and vectors independently to the implementer
and check writer. Run `rust-inputs <unit>` and save its output to
`gen/<unit>/check/inputs.sha256` following review. Run `check <unit>`,
`mutate <unit>`, and a fresh adversarial round. Resolve recorded holes and obtain
adjudication before `lock <unit>`.
After graph input changes, review their effects before updating the digest and evidence.
An implementation-free input change can still invalidate the check stamp.
For direct Cargo diagnostics set `CARGO_TARGET_DIR` to a scratch directory outside
`gen/`.
Give accepted adversarial checks to the port-tests role for separate `check/adv-<topic>.rs`
files. The selective-lock gate permits these additions after red-first.

After re-locking a dependency, run named `recheck` on its Rust consumers. Review, refresh
their input stamps, and re-lock affected units in dependency order.
