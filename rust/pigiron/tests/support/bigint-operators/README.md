# Profile 59 checkpoint fixture

`compound.js` parks while evaluating the right operand of a computed property
`**=` assignment.
Before suspension the guest selects the object, coerces the key, and reads the
old value through its getter.
Setup then replaces the object returned by the selector.
After resume the original setter receives `-27n` exactly once, the replacement
keeps `99n`, and the guest verifies the side-effect order before emitting.
The same program backs native SQLite and Chrome IndexedDB in both tuples.

| Checkpoint format | One-short grant | Exact grant | Frontier after resume |
| --- | ---: | ---: | ---: |
| `59` | 898 | 899 | 4 |
| `59+consumer-invoke-1` | 2,597 | 2,598 | 3 |

The base outbox contains `[119]`, then `[8]` and `[42]`, then the independent
verification marker `[122]`.
The consumer outbox contains one `[42]` reply and the retained resolver is retired.
A short native attempt preserves the full pending image through reopen.
The replay comparisons cover the resulting head, logical points and retained outbox.
The consumer replay compares these fields individually because the imported pending
anchor has independent transfer history.
Relabelling the image as profile 58 fails before SQLite publishes an imported head.

The headless Chrome 158.0.8127.37 runs exercised SQLite to IndexedDB and IndexedDB to
SQLite with the same reports, including exact fuel and one-short retry.
The browser suite rejects a damaged Code artifact and a relabelled predecessor image
before exposing the imported head.

```sh
cargo test --locked -p pigiron --features native-sqlite,browser-cli \
  --test bigint_operators_checkpoint
cargo build --locked -p pigiron --features native-sqlite,browser-cli --bin pigiron-browser
cargo build --locked -p pigiron --features browser-cli --target wasm32-wasip1 \
  --bin pigiron-browser
PIGIRON_VM_PROFILE=bigint-operators node rust/pigiron/browser/test-vm.mjs
PIGIRON_VM_PROFILE=consumer-invoke-bigint-operators node rust/pigiron/browser/test-vm.mjs
```
