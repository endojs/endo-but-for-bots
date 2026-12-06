# Paired computed-key installer qualification

This witness compares baseline
`29a8e179fe199e4cd8a1a6bbb2d5ca54e3350681` with candidate
`56b88a88ce1a02035f2a5c4f56fc1f611c349022`.
It keeps the frozen [baseline packet](README.md) intact.
The paired runner adds first one-short and exact-fuel trials to the original
locked guest workload.
The first funded run is discarded, the short input is refused, and the
exact retry is staged.
Refusing a zero-fuel successor reconstructs and replays that private
prefix.
The fixture checks the original receipt, replay receipt and gross debit,
committed output and exact-fuel exhaustion of the budget.

The [observer](prepare-paired.py) brackets the armed computed-name call sites
and counts existing installer roster loops and meter activity within each
bracket.
It also records proof establishment at restore.
The checked [paired observations](paired.tsv) derive from the compressed
[baseline](paired-traces/baseline.log.gz),
[candidate](paired-traces/candidate.log.gz),
[disabled](paired-traces/disabled.log.gz) and
[unconditional skip](paired-traces/skip.log.gz) traces.
These are direct logical visit and receipt observations.

## Locked and historical cases

The locked static read and runtime-computed read and write use 0, 1 or
128 newly parsed JSON names.
All nine cases retain the baseline receipts in the original matrix and
publish byte 7 after private replay.
The first one-short refusal details agree, including attempted raw,
attempted whole and last settled raw.
The measured computed operations reach the string arm of
`resolve_at_key`.
The static controls do not enter a measured dynamic-name call site.

For one or 128 new names, the baseline and disabled runs visit 822 surface
rows and 140 global rows within the selected call.
The candidate has zero installer calls and zero roster visits, including
the exact delivery, refused one-short attempt and private replay.
At zero names the baseline calls the installer and visits no roster rows.
The candidate also avoids that call.
All measured floor and table transitions are identical across the three
working builds.
Installer-local raw debit, gross debit and meter checks remain zero.

The [historical fixture](paired_history.rs) builds accepted full-container
restores with canonical names, a second positional `all` spelling, and a
reduced installed floor before the `get` name.
It links the same work bytecode before saving the image.
The armed guest computed read runs directly after rehydration, so a host
relink does not first settle the restored names.

| Layout | Restored floor / table | Candidate proof | Candidate armed surface / global visits | Floor after the computed read |
| --- | ---: | --- | ---: | ---: |
| Canonical | 472 / 472 | Established | 0 / 0 | 473 |
| Duplicate spelling | 472 / 473 | Absent | 822 / 140 | 474 |
| Reduced floor | 280 / 472 | Absent | 822 / 140 | 473 |

The computed read in every accepted layout emits byte 7 at 4,330,208 raw
and gross, 66 whole fuel units, and 48 dispatches in each working build.
Every exact run uses its full budget.
Every one-short run refuses with attempted raw 4,330,208 and last settled
raw 4,199,136.

## Mutation controls

The disabled control replaces only the selected helper call with the
previous ordered installer.
It preserves observable outcomes, but restores the pending roster visits.
The verifier requires the candidate's measured fast path rather than
semantic parity alone.

The unlocked witness uses the observable effect of installing a pending
`Map.prototype.get` on a Proxy's handler.
The working computed call visits both rosters, installs the method, and
emits byte 31 at raw 6,380,320.
The unconditional-skip mutant bypasses only the selected call and fails
the same expected-output assertion with byte 7.
This negative test retains the ordinary unlocked and historical fallback
requirements.

## Reproduction

From the repository root, use Rust 1.91.1 with locked offline dependencies,
the Moddable submodule and generated XS bundles.
The runner exports both revisions and instruments only disposable trees.
The unchecked tooling feature supplies fixture encoders for the historical
layouts. Restore and delivery use their ordinary validation paths.

```sh
packet=rust/engine/targets/native/evidence/m3/computed-key-install
logs=$(mktemp -d)
"$packet/run-paired.sh" 56b88a88ce1a02035f2a5c4f56fc1f611c349022 "$logs"
python3 -B "$packet/check-paired.py" "$logs" > "$logs/paired.tsv"
diff -u "$packet/paired.tsv" "$logs/paired.tsv"
```
