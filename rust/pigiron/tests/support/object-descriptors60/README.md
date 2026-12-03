# Profile 60 descriptor checkpoint fixture

[The shared guest](replay.js) saves the singular and plural descriptor callables,
Object and Function prototype identities, an accessor descriptor, and a Symbol-keyed
data descriptor before parking on a Promise.
The resumed guest checks that bulk definition returns its target, preserves the prototype,
reads descriptor fields in callback order, leaves the source getter uncalled, and retains
the Symbol identity and key order.

| Checkpoint tuple | One-short settlement | Exact settlement | Final frontier |
| --- | ---: | ---: | ---: |
| `60` | 794 | 795 | 5 |
| `60+consumer-invoke-1` | 4,100 | 4,101 | 3 |

Base setup costs 334 credits and verification costs 61 credits.
The base outbox records `[123]`, then `[8]` and `[42]`, then `[124]`.
The consumer publishes one tag-35 `[42]` and retires its retained resolver.
A one-short attempt leaves the pending image unchanged after reopen.
SQLite checks the canonical name encoding of saved callables and prototypes
before and after replay.
The browser harness checks both transfer directions using Chrome's IndexedDB backend,
including refusal of a genuine image relabelled as the predecessor format.

```sh
cargo test --locked -p pigiron --features native-sqlite,browser-cli \
  --test object_descriptors60_checkpoint
cargo build --locked -p pigiron --features native-sqlite,browser-cli --bin pigiron-browser
cargo build --locked -p pigiron --features browser-cli --target wasm32-wasip1 \
  --bin pigiron-browser
PIGIRON_VM_PROFILE=object-descriptors node rust/pigiron/browser/test-vm.mjs
PIGIRON_VM_PROFILE=consumer-invoke-object-descriptors node rust/pigiron/browser/test-vm.mjs
```
