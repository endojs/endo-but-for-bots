# Intrinsic manifest v29 metadata baseline

This baseline covers the 246-ID contract that adds Proxy and the ten Reflect methods.
The featureless Cargo leaf passed its six original checks and four supplemental checks with
the recorded Rust 1.91.1 compiler and the reviewed v28 dependency closure.
The original adversarial campaign killed 56 of 60 valid semantic mutations.
The Rust target emitted zero mechanical mutations for this source.
Its operators apply to whole-line guards, compound assignments and Boolean statements that
the implementation does not use in the supported form.

The four original survivors prompted three check-gap records.

- Exact inherited identities. `Map\0` aliased `Map` in the mutant.
  [Identity near-miss record](../../intrinsic-manifest-v29-identity-near-misses.md)
- Exact inherited own keys. A mutant accepted a BOM before the UTF-16 spelling of
  `constructor`. [Descriptor near-miss record](../../intrinsic-manifest-v29-descriptor-near-misses.md)
- Exact protected names. Two mutants additionally protected `constructor` and `revocable`,
  respectively. [Protection record](../../intrinsic-manifest-v29-protection.md)

A fresh reviewer upheld all three rulings against the node’s exact query and
protected-name requirements and checked the killing test recorded for each survivor.

Two original mutation definitions produced invalid test verdicts.
The order control reversed the IDs while retaining binary search, resulting in panics.
The corrected version swaps the first two IDs and uses linear lookup to isolate enumeration order.
The one-unit protection control supplied a byte string where it needed a byte character.
The corrected version protects the single code unit for `A`.

The evidence identifies the four original survivors and the corrected controls.
[Original run](original-mutation.json) · [Classifications](adjudicated-original-mutation.json) ·
[Final mutation definitions](semantic-mutants.json)

The final campaign killed all 62 semantic mutations and left zero survivors.
[Final mutation record](baseline-mutation.json)
The graph wrote a full lock after all ten checks passed and reported v29 as fresh.
[Baseline lock](baseline-lock.json) · [Graph status](baseline-status.txt)

The final leaf campaign verifies the two Proxy constructor roles independently, every new Reflect
arity, the full namespace order and Symbol tag, lifted accessors and roles, recipe order and values,
and canonical and malformed query spellings.
The protection probes cover every single UTF-16 code unit and a finite set of multi-unit spellings.
The profile 62 integration also requires the Object entry points `assign`, `seal`, and
`isSealed`.
Guest execution, artifact admission, fuel, and persisted identity behavior follow the
[guest qualification registry](../../../registries/proxy-guest-qualification.md).
