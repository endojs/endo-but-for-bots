# Amended intrinsic manifest v29 qualification

The amended contract preserves all 234 v28 identities and adds 15 identities to reach 249.
The locked Object constructor contains exactly twenty own rows, including the new
`assign`, `isSealed` and `seal` methods.
The qualified metadata also covers the complete Reflect namespace and the distinct Proxy call
and construct roles.
The original independent suite passed eight checks.
[Original check results](original-checks.txt)

A separate code adversary passed three Rust 1.91.1 probes.
It compared all 690 inherited rows, 33 global recipes, the complete Object and Reflect key
orders, and all fifteen additions.
It exercised 37,848 owner/string and 3,237 owner/Symbol pairs, 500,000 seeded queries,
concurrent first access, oversized UTF-16 inputs, and 12,000 repeated lookups.
The probes found no violation of the metadata requirements. [Probe source](independent-code-adversary.rs)

The original mutation run exercised 105 semantic edits.
It killed 59, identified 44 check gaps and one unpromised resource behavior, and produced
one invalid sort trial.
The Rust target generated zero mechanical edits.
The reverse-sort trial disrupted dependent binary searches and yielded no valid test verdict.
The corrected trial swaps the first two records and uses exact linear lookup so that it
isolates enumeration order. [Original mutation run](initial-mutation.json)

A separate replay of five historical controls confirmed that the amended suite retained
two checks and missed three previously tested cases.
The three witnesses were `Map\0`, a BOM-prefixed inherited `constructor` key, and
extra protection of the one-unit name `A`.
The two controls already killed tried to protect `constructor` and `revocable`.
[Historical probes](retained-baseline-mutation.json)

Three supplemental tests passed, bringing the suite to eleven checks.
Standalone witness runs recorded assertion failures in forty materialized mutants.
[Witness baseline](independent-witness-baseline.txt) · [Witness outcomes](independent-witness-results.tsv)
The first replay treated a missing promised owner as a setup error.
The revised supplemental check reports it as a contract assertion, so mutations that
remove a canonical owner produce valid test failures. [First replay log](first-port-mutation-attempt.txt)
They cover the 47 originally surviving protection, identity, and descriptor cases.
The full campaign killed all 109 in-contract mutants, with no invalid trials or timeouts.
A fresh adjudicator upheld the three check-gap rulings and the unpromised resource ruling.
[Ported check](ported-check.txt) · [Final mutation record](final-mutation.json)

P249S105 leaks an immutable copy per lookup even though its structural results agree.
The diagnostic distinguished its fresh allocation addresses from the original using
1024 repeated lookups.
The current closed metadata contract does not state a retained allocation bound.
Profile 62 qualifies bounded retained metadata at the integrated provider and adapter
boundary under the separate provider contract.
The historical stand-alone v29 verdict remains unpromised.
[Resource ruling](../../intrinsic-manifest-v29-amended-retained-storage.md) ·
[Integrated evidence](../../../registries/proxy-guest-qualification.md#warm-intrinsic-metadata-lookups)

The full graph lock passed all eleven checks.
The graph reports v29 and its v28 dependency fresh.
The seven file digests, both mutation hashes, and the dependency lock identity match.
[Full lock](full-lock.json) · [Status](fresh-status.txt) · [Integrity check](lock-integrity.txt)

The historical [246-ID baseline](../intrinsic-manifest-v29/report.md) remains reproducible.
Execution, metering, profile admission and persistence follow the separate guest qualification.
[Guest qualification](../../../registries/proxy-guest-qualification.md)
