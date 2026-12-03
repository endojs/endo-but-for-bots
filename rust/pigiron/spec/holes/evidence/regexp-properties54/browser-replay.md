# Profile 54 browser replay

Headless Google Chrome 158.0.8127.37 ran the `wasm32-wasip1` browser
fixture against native SQLite controls on macOS.
Each fixture ran under fresh Chrome processes across its scripted phases.

| Selector | Observation |
| --- | --- |
| `regexp-properties` | Immediate and delayed IndexedDB agreed with SQLite on setup, abort, resume and verify. Setup exhausted at 295 and completed at 296. Resume exhausted at 603 and completed at 604. Verify used 175. Output payloads by batch were `[[107], [8, 108], [109]]`. |
| `consumer-invoke-regexp-properties` | A reopened consumer exhausted at 2156 with byte-for-byte unchanged logical checkpoint, then completed at 2157 with payload `[42, 1, 3, 2]`. The SQLite control agreed on the first fuel stop, output identity, and retired resolver frontier. |
| `array-reduction` and `consumer-invoke-array-reduction` | The retained profile 53 base and consumer differential fixtures passed. |
| IndexedDB storage fixture | Publication failure and reopen phases passed, including rejection of unconfigured `54` and `54+consumer-invoke-1` imports before the authority callback. |

Both profile 54 selectors transferred pending checkpoints between SQLite and IndexedDB
in both directions.
The IndexedDB importer rejected profile 53 relabeling and a changed UTF-16 property
alias without exposing a head.
The consumer fixture also transferred the retired checkpoint and verified that the old
resolver could not be recovered.
The base fixture exercised a zero-width full match with a supplementary lookahead
capture, separate inner and outer negation under `iu`, exact source spelling and
object-valued lastIndex coercion.
The consumer tested script extensions and a backreference after reopen.

Build and run from the repository root:

```sh
cargo build --locked -p pigiron --features browser-cli,native-sqlite --bin pigiron-browser
cargo build --locked -p pigiron --features browser-cli --bin pigiron-browser --target wasm32-wasip1
PIGIRON_VM_PROFILE=regexp-properties node rust/pigiron/browser/test-vm.mjs
PIGIRON_VM_PROFILE=consumer-invoke-regexp-properties node rust/pigiron/browser/test-vm.mjs
PIGIRON_VM_PROFILE=array-reduction node rust/pigiron/browser/test-vm.mjs
PIGIRON_VM_PROFILE=consumer-invoke-array-reduction node rust/pigiron/browser/test-vm.mjs
node rust/pigiron/browser/test-indexed-store.mjs
```

The evidence covers these fixtures in Chrome and uses boundary-aligned lastIndex values.
