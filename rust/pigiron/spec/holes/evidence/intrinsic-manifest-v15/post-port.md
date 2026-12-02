# Native manifest witness verdicts

The ported witness is byte-for-byte identical to the archived native check.
The [exact-port record](exact-port.json) lists the matching implementation, check,
Cargo and graph-input digests and the witness tests that killed each original gap.
All ten tests passed against the unmodified manifest.
The [isolated Cargo attestation](isolated-cargo.json) records the pinned compiler,
frozen test invocation, Cargo lock and reviewed predecessor digests.
SpecGraph wrote a [full lock](../../../gen/intrinsic-manifest-v15/lock.json) over
seven files after checking all ten tests.

The [final mutation run](../../../gen/intrinsic-manifest-v15/mutation.json) ran all
47 semantic inputs with two jobs.
It killed 43, including all thirteen original gaps, and recorded three equivalent
survivors and one invalid result.
S34 preserves the concrete prototype's own properties because neither insertion
anchor occurs there.
S43 changes only the temporary vector's reserved capacity.
S44 gives the same order because canonical names are distinct.

S11 reverses the ordering used by exact-name lookup.
The [materialized SpecGraph check](s11-tool.log) reports assertion failures and two
tests without completed verdicts, so the mutation runner counted S11 as invalid.
S11 is excluded from the reported 43-of-43 mutation score.
