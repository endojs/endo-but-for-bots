# Strict Test262 coverage for weak built-ins

The native D2 delivery entry ran every file in four built-in directories at Test262
`be13516fb6441b950ba8a3df97eb34062c186972`.
The harness ran before lockdown and each subject ran as a strict Script.
All 302 results matched between `94cbc6180` and `b1cf002be`, including exact fuel,
dispatch counts and output counts for the 296 runs that produced a receipt.

| Built-in | Files | Pass | Unexpected throw | Weak-symbol refusal | Unsupported eval |
| --- | ---: | ---: | ---: | ---: | ---: |
| WeakMap | 141 | 97 | 39 | 4 | 1 |
| WeakSet | 85 | 59 | 25 | 1 | 0 |
| WeakRef | 29 | 19 | 10 | 0 | 0 |
| FinalizationRegistry | 47 | 34 | 13 | 0 | 0 |
| Total | 302 | 209 | 87 | 5 | 1 |

Of the 87 throws, 60 subjects passed when rerun without lockdown.
Four of the other 27 used the unavailable Test262 host method `$262.createRealm`.
The remaining 23 throws and five engine refusals exercise symbols in weak positions.
One narrower difference also reproduces with a registered symbol, which is invalid
as a weak key under both profiles.
On native consensus revision `5a4f8dd9d`, after running the trusted harness and locking down,
`new WeakMap([[Symbol.for('registered'), 1]])` and `new WeakSet([Symbol.for('registered')])`
stop the delivery before it produces a receipt.
The corresponding generic iterable constructors and direct `set` or `add` calls throw
a guest-catchable TypeError, run the `finally` block and continue after it.
This diagnostic uses a separate delivery and leaves the table's pass count unchanged.
The roster contained no async or negative tests and required no mode exclusions.
The FinalizationRegistry files exercised construction, registration and unregistration.
Explicit collection and subsequent consumer-requested notification have their own
[persistent-heap fixtures](../m6/large-collection/README.md).

The [reproduction packet](runs.tar.xz) contains the driver, pinned harness and subject
blob IDs, per-file results for both revisions, compiler logs, checksums and instructions
for repeating the comparison with an initialized Test262 checkout.
