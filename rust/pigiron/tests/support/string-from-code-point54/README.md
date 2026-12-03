# Sealed profile 54 predecessor

The shipped profile 54 VM at revision `6629096653d03d0a1f08598161fabbac5d40bf9a` produced
`profile54.sqlite` with Rust 1.91.1 and the `native-sqlite` feature.
The ignored `profile54_retention_child` test in
[`string_from_code_point54_retention.rs`](../../string_from_code_point54_retention.rs)
provides fixture generation and measurement.
The producer ran with `PIGIRON_FROM_CODE_POINT54_STEP=seed` and an empty
database path in `PIGIRON_FROM_CODE_POINT54_DB`.
It compiled and installed the supplied setup and replay sources as profile 54,
executed setup and published revision `parked`.
A separate invocation with the `measure` step on a copy recorded the original
replay work and point digest.

The original replay consumed 215 credits under `pigiron-script-work-54` and
published one tag-54 output with bytes `[54, 2]`.
It observed the same String constructor identity, checked the absence of
`String.fromCodePoint` using ordinary lookup, the `in` operator and descriptor
lookup, and ran a stored property RegExp over an intact supplementary pair
followed by an ASCII letter.
The retention test opens the sealed fixture in separate processes at 214
and 215 credits.
It verifies rollback at the short cut and compares the successful publication
with the original point digest and output.

| Item | SHA-256 |
| --- | --- |
| SQLite fixture | `125da767c7deb68c32c8fd98fc01358a95e96c9d61a59cf73256f0f8a235ee27` |
| Parked point records | `2d2da2b7c0b5f9d54f2646a8ef5719231a24d36bc259828f49eb80f48d001dfd` |
| Replayed point records | `ebbcfbc3e5a57893441a10d1c0ad792a3cedef4e6ec99d84951df9a58670f993` |
