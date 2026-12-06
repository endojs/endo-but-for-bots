# Observable effects of pending installation during iterator acquisition

Revision `6fa2c6fc06c0983657ef15bdde51e68f9fbe4bd2` ran the same strict subject
under the D2 VM entry in four fresh standalone machines.
The boot script bound the subject's branch flag and made `next` ready in every machine.
Two machines also completed native lockdown before relinking the subject.
In all four cases `next` was below the installed-name floor before delivery.

The subject makes a Proxy whose handler is a Map keyed by the target object.
`JSON.parse` interns `get` and an unrelated key.
When the optional TypedArray conversion runs, its acquired-`next` installer sees those pending
names before the subsequent Proxy read.
On an unlocked machine with the conversion disabled, the Proxy forwards the read to the
target and emits decimal 7.
With the conversion enabled, the installer creates `Map.prototype.get`, which the Proxy
now uses as its trap, and the delivery emits decimal 31.
The typed-array source and iterator are ordinary objects.
The Proxy read after conversion is the observable witness.

On the native-locked machines the standard `get` method was already present before
delivery, and both runs emitted decimal 31.
The unrelated key still advanced the persisted name floor only when the conversion ran.
The [results](observed.txt) show receipts, dispatches and name floors across the four arms.
They identify a behavior that an unconditional ready-`next` shortcut must preserve on the
unlocked standalone API and a state change a shortcut must account for on the locked path.

## Reproduction

From the matching Endo checkout with Rust 1.91.1 and the offline Cargo cache available:

```sh
engine="$PWD/rust/engine"
probe=$(mktemp -d)
mkdir "$probe/src"
cp "$engine/targets/native/evidence/m3/installer-semantics/probe.rs" "$probe/src/main.rs"
cat >"$probe/Cargo.toml" <<TOML
[package]
name = "ironhorse-installer-semantics-probe"
version = "0.0.0"
edition = "2021"

[dependencies]
ironhorse-vm = { path = "$engine/ironhorse-vm", features = ["deterministic-math"] }
ironhorse-compile = { path = "$engine/ironhorse-compile" }
TOML
cargo +1.91.1 run --offline --manifest-path "$probe/Cargo.toml"
```
