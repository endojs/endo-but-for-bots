---
id: set-composition-test262
kind: registry
target: rust
depends: [script-set-composition, durable-set-test262, test262]
affects: [TEST262-SELECT-1, TEST262-RUN-1, TEST262-REPORT-1]
---

# Native Set composition conformance shard

Reuse the 391 sorted case IDs of `durable-set-development` in the
[existing selector](../../conformance/profile.json) for profile 25.
The 186 composition cases are the entries under
`test/built-ins/Set/prototype/{difference,intersection,isDisjointFrom,isSubsetOf,isSupersetOf,symmetricDifference,union}/`.
Hash their exact UTF-8 IDs sorted by byte, with an LF following
each ID, to obtain
`4c782e279f047a130a56569f746b85bf3088df9d534aaec2338a3ae7a320b00d`.
The other 205 attempted cases are unchanged core and iterator controls.
Use pinned Test262 revision `380d42b73e4b386bdd4364655ca130b03c3ba735`
and tree SHA-256
`2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0`.

## Frozen profile 24 baseline

| Native profile 24 | Tried | Harness error | Unimplemented |
| --- | ---: | ---: | ---: |
| difference | 28 | 17 | 11 |
| intersection | 28 | 17 | 11 |
| isDisjointFrom | 25 | 15 | 10 |
| isSubsetOf | 23 | 13 | 10 |
| isSupersetOf | 25 | 15 | 10 |
| symmetricDifference | 28 | 17 | 11 |
| union | 29 | 18 | 11 |
| All composition | 186 | 112 | 74 |
| Core and iterator controls | 205 | 204 | 1 |
| Total | 391 | 316 | 75 |

The profile 24 bundle is `/private/tmp/pigiron-durable-set-native.etpbhrr7`,
based on `29d6c4af86d9bc4e0176fcf33d22d1e4b1e1f2f8` plus its frozen
local source changes. Identify the exact artifacts with these SHA-256 values.

| Evidence | SHA-256 |
| --- | --- |
| Source archive | `624c314b172b1c7e80551b585ed731e77892a9c5225be794566054d2e764dcd9` |
| Native binary | `c6931760931f30af84f2de4c6d96494893a1080997680351e2fed6aac1a54e85` |
| Runner | `234748ac3a0b06ef715ce60061abaaa7e48f0dc42a94d0bfcffb81b30817054b` |
| Selector file | `683b71b534f145bea2ccbe6b58067288743dc78ad77acd81f3a835983b0a9738` |
| Effective selector | `3594405c754571ebd72482fe8395ebf17ff4bd5a6dae52f0a722e0af3ea00a1b` |
| Native strict shard report | `dee49ccea3fbc6533f7816b9329736d78fe05f9318220284f13ed9a8db36abc2` |
| Native full report | `abeecd7dc61640318758513dc6e187a5c6bbf11ab376cc2f3cebdd36d06d6fda` |
| Body diagnostics | `317a1731b0ab58d1d092e10c9feb0b5214781952c6a95e2ad5d58b407c2b4bf7` |
| Direct probes | `05c13a380ec72193fe783cb2d76c208c39ee0e6b3813dff2de564656ee5291b1` |

Composition diagnostics for 112 official harness errors had 21 further
harness errors, 14 normal replies and 77 throws with profile 24.
The other 74 rows retained unimplemented dispositions.
These replies characterize the predecessor. They count as zero official passes.

## Profile 25 acceptance

Freeze a native release binary and its inputs. Run explicit
`--script-profile 25 --shard durable-set-development`, then the full strict
inventory with the same binary, corpus, runner and selector.
Verify the 391 attempted rows match their full-run counterparts, and compare
selection and outcomes with profile 24 by exact case ID.
Review every changed disposition. Preserve independent feature gates
such as BigInt, classes, realm creation and host GC.
Preserve the official harness, strict variants and global descriptor rules.
A failure in the official harness stays a harness error. A frozen method
assignment or upstream writable/configurable descriptor expectation is a
locked-realm divergence under the inherited override rule; keep the test.
Record hashes of the source, runner, selector, corpus, binary and reports.

Use the profile 24 diagnostic procedure with unchanged official bodies and
specific harness failures documented separately. Exercise behavior directly
with independent native vectors, including own descriptor overrides on
extensible argument objects, statically and dynamically captured methods,
both traversal paths, all contractual throws, detached result and private
state behavior. Report body diagnostic result/reason separately.
Run SQLite cold, reopen and rollback acceptance, and preserve supported
target transfer and reopen parity. An official run blocked by the harness
does not by itself establish the feature.
