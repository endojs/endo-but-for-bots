# Profile 61 JSON checkpoint

The [guest fixture](replay.js) saves the canonical JSON namespace and both methods,
parses a String containing a lone surrogate, and waits on a Promise.
After wake, a saved method parses a fresh object and a reviver stages an outbound record
before serialization runs.
The guest checks reviver order, the root toJSON call, the replacer, and a later getter.
It also checks saved references and the parsed and serialized UTF-16 result.

| Tuple | One-short settlement | Exact settlement | Final frontier |
| --- | ---: | ---: | ---: |
| `61` | 882 | 883 | 5 |
| `61+consumer-invoke-1` | 2,812 | 2,813 | 3 |

Base setup uses 225 credits and verification uses 174.
The base outbox records `[123]`, then `[8]` and `[42]`, then `[124]`.
The consumer publishes one tag-35 record `[42]` and retires its resolver.
A short settlement leaves the durable image and outbox unchanged on reopen.
The successful retry and uninterrupted control agree on the resulting checkpoint.

The [consumer checkpoint](profile61-consumer.sqlite) was produced by the debug
`pigiron-browser` executable using `consumerNativeExport`, profile `json`,
and a fresh SQLite database.
It holds the saved guest, native identities and live resolver at frontier 2.
Its SHA-256 is `e310577bc744a4f066cac34d43de9254d5490443606a2e710d74326b4995475d`.
A fresh capture with the final locked native build produced identical bytes.
The corresponding WASI build passed both checkpoint transfer directions in headless
Chrome 158.0.8127.37 for the base and consumer tuples.

```sh
cargo test --locked -p pigiron --features native-sqlite,browser-cli --test json61_checkpoint
cargo build --locked -p pigiron --features native-sqlite,browser-cli --bin pigiron-browser
cargo build --locked -p pigiron --features browser-cli --target wasm32-wasip1 --bin pigiron-browser
PIGIRON_VM_PROFILE=json node rust/pigiron/browser/test-vm.mjs
PIGIRON_VM_PROFILE=consumer-invoke-json node rust/pigiron/browser/test-vm.mjs
```
