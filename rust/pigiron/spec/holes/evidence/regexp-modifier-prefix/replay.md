# RegExp modifier prefix mutation replay

The audit used the pinned SpecGraph Rust target, Rust 1.91.1, the default featureless
profile, and one mutation worker.
The target found zero mechanical mutation sites.
The first round used [S01–S10](extra.json).
The [second-round mutation set](all-extra.json) adds S11–S18.
The [third-round mutation set](cumulative-extra.json) adds S19–S24.
The [fourth-round mutation set](state-and-callback-extra.json) adds S25–S30.

| Suite | Clean tests | Killed | Survived | Invalid | Timeout |
| --- | ---: | ---: | ---: | ---: | ---: |
| Original | 5/5 | 4 | 6 | 0 | 0 |
| With the [modifier boundary checks](../../../../gen/regexp-modifier-prefix/check/adv-modifier-boundaries.rs) | 9/9 | 10 | 0 | 0 |
| Modifier boundary checks, second-round mutations | 9/9 | 5 | 3 | 0 | 0 |
| With the [modifier contract checks](../../../../gen/regexp-modifier-prefix/check/adv-modifier-contract.rs), first two rounds | 11/11 | 18 | 0 | 0 |
| Modifier contract checks, all three rounds | 11/11 | 22 | 2 | 0 | 0 |
| With the [domain and list checks](../../../../gen/regexp-modifier-prefix/check/adv-modifier-domain-and-list-limits.rs), all three rounds | 13/13 | 24 | 0 | 0 |
| Domain and list checks, fourth-round mutations | 13/13 | 2 | 4 | 0 | 0 |
| With the [state and callback checks](../../../../gen/regexp-modifier-prefix/check/adv-modifier-state-and-callback.rs), all four rounds | 16/16 | 30 | 0 | 0 |

Each survivor failed the indicated new check with the verdict
`Error: "specgraph assertion"` when run in isolation.

| Mutant | Test target | Failing check |
| --- | --- | --- |
| S03 | `adv-modifier-boundaries` | `global_only_flags_decline_without_charging` |
| S04, S05 | `adv-modifier-boundaries` | `delimiter_lookalikes_are_left_unconsumed` |
| S06, S07 | `adv-modifier-boundaries` | `equivalent_mixed_lists_have_equal_updates` |
| S08 | `adv-modifier-boundaries` | `opener_ends_before_a_nul_in_the_body` |
| S11, S12 | `adv-modifier-contract` | `logical_updates_and_prefix_offsets_determine_equality` |
| S13 | `adv-modifier-contract` | `only_exact_ascii_modifier_starters_dispatch` |
| S19 | `adv-modifier-domain-and-list-limits` | `only_modifier_starters_dispatch_across_the_decoded_domain` |
| S22 | `adv-modifier-domain-and-list-limits` | `long_lists_charge_all_constituents_before_pattern_error` |
| S25, S26 | `adv-modifier-state-and-callback` | `exact_terminals_at_each_list_and_delimiter_state` |
| S27 | `adv-modifier-state-and-callback` | `callback_can_parse_an_independent_prefix_before_returning` |
| S30 | `adv-modifier-state-and-callback` | `offset_is_relative_to_the_opener_across_compact_word_boundaries` |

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
state_and_callback="$evidence/state-and-callback-extra.json"
rm -f "$unit/mutation.json"
mv "$unit/check/adv-modifier-boundaries.rs" "$unit/check/adv-modifier-contract.rs" \
  "$unit/check/adv-modifier-domain-and-list-limits.rs" \
  "$unit/check/adv-modifier-state-and-callback.rs" "$scratch/"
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
before=0
node "$tool" --root "$scratch" mutate regexp-modifier-prefix --jobs 1 --rerun \
  --extra "$state_and_callback" --only S25,S26,S27,S28,S29,S30 || before=$?
test "$before" -eq 1

mv "$scratch/adv-modifier-state-and-callback.rs" "$unit/check/"
node "$tool" --root "$scratch" check regexp-modifier-prefix --allow-unlocked-changes
node "$tool" --root "$scratch" mutate regexp-modifier-prefix --jobs 1 --rerun \
  --extra "$state_and_callback"
```

The [extended boundary checks](../../../../gen/regexp-modifier-prefix/check/adv-modifier-extended-boundaries.rs)
cover the first body slash and charge refusal after a long duplicate list.
The fifth round killed three of six new mutations before the port, and five after.
S34 toggles a bit only when the sticky duplicate error already prevents a result.
All 18 checks passed, and the [36-input replay](extended-boundaries-cumulative-extra.json)
killed all 35 non-equivalent mutations without a timeout or invalid result.

The [work-bound checks](../../../../gen/regexp-modifier-prefix/check/adv-modifier-work.rs)
detected a pre-scan beyond a refused callback, a search past the colon, and a copy
of the entire input. The other seven sixth-round mutations already failed the suite.
Both new checks passed at the public Rust boundary.
The [46-input replay](work-cumulative-extra.json) killed 45 distinct mutations.
S34 remained equivalent. No mutation timed out or produced an invalid verdict.
The timing comparisons detect work that grows with unread input. Source review
also checked for fixed allocations and callback-independent work.

The [state-based work checks](../../../../gen/regexp-modifier-prefix/check/adv-modifier-work-states.rs)
also exercise refusal inside the removal list and an invalid delimiter with unread input.
The clean suite passed 22/22. Both faulted implementations failed their respective
assertions. The [48-input cumulative replay](work-states-cumulative-extra.json)
killed all 47 non-equivalent mutations with zero invalid verdicts and zero timeouts.

The eighth review added checks for nested callback scope and work after a terminal
decision, bringing the suite to 26 passing checks.
The [60-input replay](reentrant-terminal-cumulative-extra.json) killed all 58 observable
mutations with zero timeouts and zero invalid results.
S34 retains its earlier classification.
S57 advances a private cursor before propagating a refused charge.
The error returns before the cursor can affect a read, callback, or result.
