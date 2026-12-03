# Independent v21 intrinsic manifest review

The candidate satisfies the leaf contract on source review and passes all 18 frozen checks under Rust 1.91.1.
The private identity sum reserves retained and novel identities before the object table is built.
Row copying preserves v20 descriptors, both accessor slots, prototype links, static and compartment global recipes, scalar slots and the existing symbol registry.
The overlay adds the expected Array species accessor and three Array.prototype links in their specified positions, and preserves the iterator alias.
The native receiver behavior of the getter, the VM tuple, and wire or compartment behavior belong to integration qualification and were outside this leaf review.

All 55 semantic mutations have distinct replacements against exactly one matching candidate region and compile when applied independently.
The frozen blind checks kill 52 and leave three genuine, reproducible exactness gaps.
There were no compile-only failures or equivalent survivors.

| Mutation | Required invariant | Concrete witness |
| --- | --- | --- |
| Q45 | Exact UTF-8 canonical names | The compatibility-width alias `Ａrray.prototype.every` must miss while `Array.prototype.every` resolves. |
| Q46 | Exact UTF-16 own string comparison | Replacing a code unit in the installed string key `filter` with a different unit having the same low byte must miss even when it forms an unpaired surrogate. |
| Q53 | v20 protected-name predicate | Replacing a code unit in protected `eval` with a different unit having the same low byte must leave it unprotected. |

The blind variants insert noncanonical UTF-8 characters and append or prepend invalid UTF-16 units.
Those probes cover general length changes and malformed inputs but cannot distinguish the surviving width normalization and unit truncation faults.
The separately withheld witness suite passes 3/3 on the unchanged candidate and fails exactly its relevant test on each surviving mutant.
The frozen checks alone do not support an all-mutants-killed adjudication.

The candidate SHA-256 is `58ebd4bbfc8b686bb053dc2dc55a809d7b5689046191c0d2e487c44cb8753ce1`.
The frozen checks SHA-256 is `35f5629ebe9bbc2361b56b7fcd782dcfc159743935574deb8b59e9d359ead07c`.
