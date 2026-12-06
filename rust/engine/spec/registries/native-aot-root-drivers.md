---
id: native-aot-root-drivers
kind: registry
target: rust
depends: [native-aot-child-delivery, native-aot-rooted-entries]
affects: [IH-AOT-IDENTITY-1, IH-AOT-VERIFY-1, IH-AOT-AUTHORITY-1, IH-RSM-FUEL-1]
---

# Verify the delivered roots of the synchronous child history

Use the five complete, frozen root Scripts of the [child delivery fixture](../../targets/native/fixtures/native-aot-child-delivery).
At revision `f7b9b2342` the profile-3 producer accepts the 218-byte second-child driver.
It refuses the seed, invoke, refusals and authority drivers, which contain 909, 643,
835 and 812 bytes of ordinary unlinked code respectively.
The earlier SQLite trial ran those roots through a trusted linked-code entry.

For this trial, assign envelope version 1, strict Script goal 1, root-driver profile 4
and trusted input context 2.
Hash the exact source, code, symbols and metadata under the existing packet formulas.
Use the same compiler, symbol relocation, VM, catchable completions and delivery meter.
The typed entry compares the artifact ID, entry zero, context and exact requested UTF-16
with the trusted binding before linking any code.
A mapped child continues to accept only its context-1 profile-3 artifacts.

Reconstruct every capture and catch table from ordinary bytecode.
Compare the entire metadata section, including entries without a handler.
The [value transfers](native-aot-root-driver-values.md) and
[handler transfers](native-aot-root-driver-handlers.md) define profile 4.
One cold admission budget covers artifacts verified for the root, the mapped catalog
and the restored callables, including any repeated verifications.
Apply the packet's byte and work caps to their sum and its scratch cap to each verification.
Reuse an admitted immutable handle across deliveries without charging verification again.
A refused cold verification can end that open before delivery.

Repeat uninterrupted and fresh-process SQLite histories using the typed authorized entry
for all five roots.
Compare ordered effects, exact raw and whole fuel, dispatch count, semantic state and
allocator records with the preceding independently pinned trial.
Exercise the exact-funded retry from the same predecessor, wrong home and absent grant.
Keep a separate result for suspended frames and queued guest work.
