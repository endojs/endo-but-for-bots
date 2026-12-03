# Profile 59 consumer checkpoint

The optimized native producer built from `5c898538d0d264d5e7d0dbf913acd8a8649e8fbe`
created [profile59-consumer.sqlite](profile59-consumer.sqlite) in a fresh directory.
That committed runtime predates profile 60.
It entered through the native `consumerNativeExport` command with the
`bigint-operators` fixture on Darwin arm64 with Rust 1.91.1.

The [guest seed](../bigint-operators/compound.js) suspends while evaluating the
right operand of a computed member `**=`.
The producer retains the live resolver pin and clears the guest resolver binding
before publishing revision `pending` at frontier `2`.
The selected Reference survives changing the guest variable that originally
selected its base.
The pending checkpoint has no outbox batch.

| Evidence | SHA-256 |
| --- | --- |
| Native producer executable | `88ce0ffd6bfa5039139664ed0840ec31249767e2d92e92dfdab957d4cecd793e` |
| Producer JSON reply | `14d3a67c7e2eee58294b6f2ebc5ab8f1ff39622de9f34e2b2700576ce0136125` |
| Pending SQLite file | `3b19433f58b7d1a36e2cee8cf0de3d75be9ed30f6d4900d971a178c886a37955` |
| Pending committed points | `3ac73f542b635ce5532552177bd21ab678fe3e14c914026dd832b6abf29f47ca` |
| Retired committed points | `b5f4e49718d7ad10edb7d8b7272e03db32f9486d3ca8b938ade2c875ac19ee78` |

The [retention test](../../object_descriptors59_retention.rs) reopens a private copy.
A delivery with 2,597 credits consumes its full grant and leaves the pending point
image, head and outbox unchanged.
The same consumer input at 2,598 credits retires the pin and publishes one output,
tag 35 at ordinal 0 containing byte 42, at revision `retired` and frontier `3`.

A separate private copy executes the [old descriptor witness](old-descriptors.js).
It checks the data field order `enumerable,configurable,writable,value` and the
accessor field order `enumerable,configurable,get,set`, inspecting the getter's
identity without invoking it.
Both plural Object methods are absent and their attempted calls throw TypeError.
The [two-argument create witness](rejected-create.js) reports unsupported and
rolls back its staged write and output.
The successful witness completes with exactly 532 Script credits and publishes the
two tag-35 payloads `[59, 0]` and `[59, 1]` in that ordinal order.

To reproduce the checkpoint, run the archived native producer from the repository root.
The destination directory must be fresh because the export command also seeds
independent control and retry databases.

```sh
runtime=5c898538d0d264d5e7d0dbf913acd8a8649e8fbe
snapshot=$(mktemp -d /tmp/pigiron-59-runtime.XXXXXX)
capture=$(mktemp -d /tmp/pigiron-59-capture.XXXXXX)
git archive "$runtime" Cargo.toml Cargo.lock rust | tar -x -C "$snapshot"
(
  cd "$snapshot"
  cargo build --release --locked -p pigiron --features native-sqlite,browser-cli \
    --bin pigiron-browser
)
printf '{"command":"consumerNativeExport","profile":"bigint-operators","database":"%s/pending.sqlite"}\n' \
  "$capture" | "$snapshot/target/release/pigiron-browser" >"$capture/producer.json"
```
