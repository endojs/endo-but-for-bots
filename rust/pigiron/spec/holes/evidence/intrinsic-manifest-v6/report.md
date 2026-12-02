# Intrinsic manifest v6 check campaign

The independent [pre-port record](before-port.json) contains all 79
[semantic mutants](semantic-mutants.json).
The original suite killed 51 and accepted 28.
The independent [verdict summary](independent-verdicts.txt) and
[raw Cargo output](independent/) record an original pass and an assertion
failure on each of the 26 contract-changing survivors.

| Hole | Contract | Mutants first killed after porting |
| --- | --- | --- |
| [Identity](../../intrinsic-manifest-v6-identity.md) | INTRINSIC-V6-ID-1 | V6S03, V6S05–V6S09, V6S15 |
| [Own keys](../../intrinsic-manifest-v6-own-keys.md) | INTRINSIC-V6-SHAPE-1 | V6S53–V6S55, V6S57, V6S58, V6S62, V6S77 |
| [Globals and symbols](../../intrinsic-manifest-v6-globals.md) | INTRINSIC-V6-GLOBALS-1 | V6S38–V6S41, V6S43–V6S46, V6S48, V6S49, V6S76 |
| [WASI identity bridge](../../intrinsic-manifest-v6-wasi-bridge.md) | INTRINSIC-V6-HOST-1 | V6S73 |

V6S10 reverses the input order of the two added identities before sorting by
unique name, so the published order and lookups are equivalent.
V6S69 trims inherited string values.
Every predecessor string value is either empty or has no leading or trailing
whitespace, so the lift produces the same values, including tags with spaces
between words.

## Browser host

The [replay script](run-browser-bridge.sh) builds the same Wasm command as
the ported bridge check and runs it in Chrome using PigIron's
conformance browser adapter.
The [original](browser-original.jsonl) ran successfully under HeadlessChrome 158.
The [V6S73 mutant](browser-V6S73.jsonl) added one import, `random_get`, and
failed to instantiate under the same browser host.
The linked command verifies that both directions of the metadata identity
bridge preserve the published identities.

## Final run

The checker passed all 12 Cargo tests.
The final campaign ran all 79 mutants with three jobs and killed all 77
contract-changing mutants.
It recorded zero invalid variants and zero timeouts.
V6S10 and V6S69 were the only survivors, both equivalent.
The [mutation record](../../../../gen/intrinsic-manifest-v6/mutation.json)
identifies the killing check for every ported finding.

The closed-world review found that the original GLOBALS-1 wording left symbol query
aliases unspecified. The revised node explicitly preserves v5's lookup result for
every string. Independent adjudication accepted the revised ruling. All twelve checks
passed again, and the full 79-mutant rerun rejected 77 variants with the same two
equivalent survivors, V6S10 and V6S69.
