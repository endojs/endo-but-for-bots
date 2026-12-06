# Ordinary strict Script restart control

Run from the repository root.

```sh
RUST_MIN_STACK=33554432 cargo test --offline --locked -p endo \
  --features native-delivery --test native_aot_rooted_ordinary -- --nocapture
```

To collect ordinary compiler atoms and disassembly, set `IH_RESTART_DUMP` to an existing directory.
The test also prints disassembly without that variable.

The baseline ran before implementation changes at `1d7e774bca43dedc28b08805500ac6ab6e06b0cb`.
The ordinary compiler compiled both strict Scripts into a locked native delivery catalog.
The uninterrupted reference published the seed and invoked its successor within the same host.
Separate child processes published the equivalent seed and opened that SQLite checkpoint.
The two committed effects were tag 7 with bytes `[1, 1, 1, 1]` then
`[47, 47, 8, 48, 47, 8, 51, 51]`.

The first effect checks the durable alias and distinctions among sibling and second-activation functions.
The second checks detached reads through the root, read-after-write sharing in both activations and
isolation between equal-valued cells, then both readers' observation of the updated home global.
This tests one guest environment.

Both successful deliveries cost 18,994,072 raw and 289 whole fuel.
A replay of the accepted delivery cost 272 dispatches.
The ordinary host compares the full replay outcome with the original journal entry.
The reopened host first tried 288 whole fuel.
The attempt reached raw 18,994,072 with 18,863,000 last settled raw and zero fuel remaining.
The committed predecessor and staged input and effect counts showed no change.
Retrying at 289 whole fuel published the expected effects with zero fuel remaining.

| Script | Code bytes | Code SHA-256 | Symbols SHA-256 |
| --- | ---: | --- | --- |
| [Seed](ordinary-seed.js) | 215 | `8a780868a06a8ad0871b77b276b8525244651109cd04646b29d9a0031900b576` | `76b683dc0b7fed2e2aa61d0591946d9fb8ef7d854c144038a7d55c8ad155a040` |
| [Invoke](ordinary-invoke.js) | 366 | `df8c44d246477f29da6e06435af737a837daa7371edcd44379c7ae5a49925acc` | `9030e2c3e3b7391b6fa249d67841923fbbc0b33a0f41bd9a6dbe354b874bac5b` |
