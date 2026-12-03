# Profile 55 browser replay

Headless Google Chrome 158.0.8127.37 on macOS ran the `wasm32-wasip1` fixtures
against native SQLite controls using Node 22.23.4.
Each scripted phase ran in a separate Chrome process on the same browser profile.
The pending checkpoints transferred in both directions between SQLite and IndexedDB.

| Selector | Observations |
| --- | --- |
| `string-from-code-point` | Immediate and delayed IndexedDB matched SQLite for setup, resume and verify. Setup exhausted at 222 credits and completed at 223. Resume exhausted at 291 and completed at 292. Verify used 88. The three output batches were `[[110], [8, 111], [112]]`. |
| `consumer-invoke-string-from-code-point` | Typed import and a fresh reopen exhausted at 1924 credits with an unchanged logical checkpoint. Exact retry consumed 1925 and published `[42, 4, 0, 2]` at ordinal zero with tag 35 and retired frontier 3. SQLite agreed on the fuel stop and output. A second typed handoff retained the retired output and left the resolver unrecoverable. |
| `regexp-properties` and `consumer-invoke-regexp-properties` | Both retained profile 54 selectors passed their existing SQLite and IndexedDB differential fixtures. |
| IndexedDB storage fixture | Before-submission, seed and reopen phases passed. Unconfigured typed imports for `55` and `55+consumer-invoke-1` were rejected before the authority callback. |

Both profile 55 fixtures checked the exact saved method identity across
compartments and invoked separately saved bound references after the await.
The base fixture asserted getter, number-hint and fallback conversion order,
and compared the resulting surrogate pair and lone trail surrogate by UTF-16 value.
The consumer fixture additionally exercised nested reentry and checked that
negative zero contributed NUL before a lone lead surrogate.
Typed IndexedDB import rejected profile 54 relabeling and independently damaged
saved-property and bound-target native name bytes without exposing a head.

Build and run from the repository root:

```sh
cargo build --locked -p pigiron --features browser-cli,native-sqlite --bin pigiron-browser
cargo build --locked -p pigiron --features browser-cli --bin pigiron-browser --target wasm32-wasip1
PIGIRON_VM_PROFILE=string-from-code-point node rust/pigiron/browser/test-vm.mjs
PIGIRON_VM_PROFILE=consumer-invoke-string-from-code-point node rust/pigiron/browser/test-vm.mjs
PIGIRON_VM_PROFILE=regexp-properties node rust/pigiron/browser/test-vm.mjs
PIGIRON_VM_PROFILE=consumer-invoke-regexp-properties node rust/pigiron/browser/test-vm.mjs
node rust/pigiron/browser/test-indexed-store.mjs
```
