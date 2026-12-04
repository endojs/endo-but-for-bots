# RegExp modifier prefix mutation replay

The audit used the pinned SpecGraph Rust target, Rust 1.91.1, the default featureless
profile, and one mutation worker.
The target found zero mechanical mutation sites.
[Semantic mutations](extra.json) supplied ten additional cases.

| Suite | Clean tests | Killed | Survived | Invalid | Timeout |
| --- | ---: | ---: | ---: | ---: | ---: |
| Original | 5/5 | 4 | 6 | 0 | 0 |
| With the [modifier boundary checks](../../../../gen/regexp-modifier-prefix/check/adv-modifier-boundaries.rs) | 9/9 | 10 | 0 | 0 |

Each original survivor failed the indicated new check with the verdict
`Error: "specgraph assertion"` when run in isolation.
All names below are in the `adv-modifier-boundaries` test target.

| Mutant | Failing check |
| --- | --- |
| S03 | `global_only_flags_decline_without_charging` |
| S04, S05 | `delimiter_lookalikes_are_left_unconsumed` |
| S06, S07 | `equivalent_mixed_lists_have_equal_updates` |
| S08 | `opener_ends_before_a_nul_in_the_body` |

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
extra="$root/spec/holes/evidence/regexp-modifier-prefix/extra.json"
rm -f "$unit/mutation.json"
mv "$unit/check/adv-modifier-boundaries.rs" "$scratch/"
node "$tool" --root "$scratch" check regexp-modifier-prefix --allow-unlocked-changes
before=0
node "$tool" --root "$scratch" mutate regexp-modifier-prefix --jobs 1 --extra "$extra" || before=$?
test "$before" -eq 1

mv "$scratch/adv-modifier-boundaries.rs" "$unit/check/"
node "$tool" --root "$scratch" check regexp-modifier-prefix --allow-unlocked-changes
node "$tool" --root "$scratch" mutate regexp-modifier-prefix --jobs 1 --rerun --extra "$extra"
```
