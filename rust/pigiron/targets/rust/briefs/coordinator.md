Declare `target: rust` for the unit and mark all relevant decisions with typed `affects:`
links. Instantiate the manifest template in `gen/<unit>/Cargo.toml`.
Record Cargo's lockfile and Rust 1.91.1's compiler identity. From that directory run
`rustup run 1.91.1 cargo generate-lockfile --offline` after the source exists.
Write `rustup run 1.91.1 rustc -vV | sed '/^host:/d'` to `compiler.txt`.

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
