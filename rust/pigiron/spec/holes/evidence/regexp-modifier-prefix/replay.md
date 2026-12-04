# RegExp modifier prefix mutation replay

The audit used the pinned SpecGraph Rust target, Rust 1.91.1, the default featureless
profile, and one mutation worker.
The target found zero mechanical mutation sites.
The first round used [S01–S10](extra.json).
The [second-round mutation set](all-extra.json) adds S11–S18.
The [cumulative mutation set](cumulative-extra.json) adds S19–S24.

| Suite | Clean tests | Killed | Survived | Invalid | Timeout |
| --- | ---: | ---: | ---: | ---: | ---: |
| Original | 5/5 | 4 | 6 | 0 | 0 |
| With the [modifier boundary checks](../../../../gen/regexp-modifier-prefix/check/adv-modifier-boundaries.rs) | 9/9 | 10 | 0 | 0 |
| Modifier boundary checks, second-round mutations | 9/9 | 5 | 3 | 0 | 0 |
| With the [modifier contract checks](../../../../gen/regexp-modifier-prefix/check/adv-modifier-contract.rs), first two rounds | 11/11 | 18 | 0 | 0 |
| Modifier contract checks, all three rounds | 11/11 | 22 | 2 | 0 | 0 |
| With the [domain and list checks](../../../../gen/regexp-modifier-prefix/check/adv-modifier-domain-and-list-limits.rs), all three rounds | 13/13 | 24 | 0 | 0 |

Each survivor failed the indicated new check with the verdict
`Error: "specgraph assertion"` when run in isolation.
The first four names are in the `adv-modifier-boundaries` test target.
The next two are in `adv-modifier-contract`, and the last two are in
`adv-modifier-domain-and-list-limits`.

| Mutant | Failing check |
| --- | --- |
| S03 | `global_only_flags_decline_without_charging` |
| S04, S05 | `delimiter_lookalikes_are_left_unconsumed` |
| S06, S07 | `equivalent_mixed_lists_have_equal_updates` |
| S08 | `opener_ends_before_a_nul_in_the_body` |
| S11, S12 | `logical_updates_and_prefix_offsets_determine_equality` |
| S13 | `only_exact_ascii_modifier_starters_dispatch` |
| S19 | `only_modifier_starters_dispatch_across_the_decoded_domain` |
| S22 | `long_lists_charge_all_constituents_before_pattern_error` |

Run from the repository root with the pinned workflow installed.
Only the copied unit receives changes during replay.

```sh
set -e
root="$PWD/rust/pigiron"
scratch="$(mktemp -d)"
mkdir "$scratch/gen"
for entry in spec targets .specgraph; do
  ln -s "$root/$entry" "$scratch/$entry"
done
for entry in "$root"/gen/*; do
  if [ "${entry##*/}" = regexp-modifier-prefix ]; then
    cp -R "$entry" "$scratch/gen/"
  else
    ln -s "$entry" "$scratch/gen/"
  fi
done
unit="$scratch/gen/regexp-modifier-prefix"
tool="$root/.specgraph/workflow/tools/specgraph.ts"
evidence="$root/spec/holes/evidence/regexp-modifier-prefix"
extra="$evidence/extra.json"
combined="$evidence/all-extra.json"
cumulative="$evidence/cumulative-extra.json"
rm -f "$unit/mutation.json"
mv "$unit/check/adv-modifier-boundaries.rs" "$unit/check/adv-modifier-contract.rs" \
  "$unit/check/adv-modifier-domain-and-list-limits.rs" "$scratch/"
node "$tool" --root "$scratch" check regexp-modifier-prefix --allow-unlocked-changes
before=0
node "$tool" --root "$scratch" mutate regexp-modifier-prefix --jobs 1 --extra "$extra" || before=$?
test "$before" -eq 1

mv "$scratch/adv-modifier-boundaries.rs" "$unit/check/"
node "$tool" --root "$scratch" check regexp-modifier-prefix --allow-unlocked-changes
node "$tool" --root "$scratch" mutate regexp-modifier-prefix --jobs 1 --rerun --extra "$extra"
before=0
node "$tool" --root "$scratch" mutate regexp-modifier-prefix --jobs 1 --rerun \
  --extra "$combined" --only S11,S12,S13,S14,S15,S16,S17,S18 || before=$?
test "$before" -eq 1

mv "$scratch/adv-modifier-contract.rs" "$unit/check/"
node "$tool" --root "$scratch" check regexp-modifier-prefix --allow-unlocked-changes
node "$tool" --root "$scratch" mutate regexp-modifier-prefix --jobs 1 --rerun --extra "$combined"
before=0
node "$tool" --root "$scratch" mutate regexp-modifier-prefix --jobs 1 --rerun \
  --extra "$cumulative" || before=$?
test "$before" -eq 1

mv "$scratch/adv-modifier-domain-and-list-limits.rs" "$unit/check/"
node "$tool" --root "$scratch" check regexp-modifier-prefix --allow-unlocked-changes
node "$tool" --root "$scratch" mutate regexp-modifier-prefix --jobs 1 --rerun --extra "$cumulative"
```
