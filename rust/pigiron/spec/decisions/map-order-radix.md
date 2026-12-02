---
id: map-order-radix
kind: decision
status: decided
affects: [MAP-ORDER-NEXT-1, MAP-ORDER-UPDATE-1, MAP-ORDER-RECORD-1, MAP-ORDER-WORK-1, MAP-ITERATION-1]
---

# Fixed-width radix masks for live Map positions

## Decision

Index live unsigned 64-bit insertion positions with up to 16 levels of fixed-size
radix masks.
Each mask has a corresponding point key, and an absent child bit discards its
whole ordinal range without checking individual positions.
A successor checks the path of the cursor's lower bound and, when needed,
descends one higher subtree.
Deleting the last live descendant removes the corresponding mask.
The index can use the same transactional exact-point read interface across
memory, SQLite and the browser.
The point-key Map index remains separately addressable from the Map's metadata.

## Alternatives

Seeking the next surviving ordinal in the backing store needs an ordered range
operator that merges staged changes without sweeping masked committed entries.
A linked list of live entries also needs a way to locate the next member for a
committed cursor whose yielded position has since been removed.
Leaving a forwarding pointer at every deleted position would make such a step
depend on gap size.
