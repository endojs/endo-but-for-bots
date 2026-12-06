# Native computed property installer baseline

The probe archives revision `29a8e179f` into a disposable tree.
It uses the checked-in readiness counters for actual surface/global roster iterations,
raw/gross fuel and delivery checks, and adds a call-site counter immediately before
the three ordinary computed-name installation calls.
The counters record whether each operation ran before or after the delivery meter was armed.

From the repository root, with the Rust 1.91.1 offline dependencies and generated
XS bootstrap bundles available:

```sh
packet=rust/engine/targets/native/evidence/m3/computed-key-install
export IH_KEY_TARGET_DIR=$(mktemp -d)
logs=$(mktemp -d)
"$packet/run.sh" >"$logs/observed.log" 2>&1
"$packet/run.sh" . skip >"$logs/skip.log" 2>&1
python3 -B "$packet/summarize.py" "$logs/observed.log" >"$logs/observed.tsv"
python3 -B "$packet/summarize.py" "$logs/skip.log" >"$logs/skip.tsv"
```

Each locked case opens a fresh Program history, delivers and publishes the seed
that stores the runtime key value, then reopens its committed MemoryStore.
The measured delivery parses 0, 1, or 128 new nonintrinsic JSON keys, then runs
one statically named read, one runtime-computed read, or one runtime-computed write.
A zero-fuel successor triggers private replay of the successful delivery, which is
then published and checked.
The installed floor, symbol table, and roster visits come from the VM counters.
The delivery receipt and replay receipt are checked separately from installer-local
meter movement.
The log phase markers distinguish seed preparation, reopening, delivery and recovery.
Recovery phase totals can include the refused successor as well as the successful replay.

The second test uses a raw standalone unlocked Interp admitted by the direct VM delivery API.
It holds a pending `Map.prototype.get` name until the measured guest action, and later
uses a Map as a Proxy handler to distinguish whether the install actually happened.
The `skip` scratch mode bypasses the ordinary computed-name installer call sites
unconditionally and runs only this semantic control.
This experimental counterfactual demonstrates the effect of an unconditional shortcut.
The fixture measures logical loop counts and deterministic fuel, with no timing claim.

## Observed

The locked computed read and write both reached the non-index string arm of
`resolve_at_key` (`interp/property/keys.rs:546`).
Neither `to_read_key` nor `to_property_id` ran in these cases.
With one or 128 pending names, the branch visited 822 surface rows and 140 global
rows per armed execution, including private replay.
Both computed forms reached the installer with zero names but visited no roster rows.
The static form visited no armed roster rows in all three sizes.
The selected installer recorded zero raw debit, gross debit, and meter checks.
All locked variants emitted byte 7 and replayed at the original raw receipt.

| Locked access | Raw, 0 names | Raw, 1 name | Raw, 128 names |
| --- | ---: | ---: | ---: |
| Static read | 3,461,240 | 3,855,024 | 60,731,416 |
| Computed read | 3,657,848 | 4,051,632 | 60,928,024 |
| Computed write | 3,919,992 | 4,313,776 | 61,190,168 |

Cold reopen established the proof with 1,024 name lookups and 70 history probes
per case, recorded separately from installer-local work.
The measured Program's pre-arm script relink added three catalog names and
visited 822 surface rows and 140 global rows across all variants.
The armed dynamic branch at 128 names moved the floor from 472 to 600.

The unlocked static control emitted byte 7 (raw 6,183,688, whole 94) and
kept its floor at 91.
The unlocked computed control emitted byte 31 (raw 6,380,320, whole 97), moved
its floor from 91 to 93 and created three live slots in the installer.
The unconditional skip still reached `resolve_at_key` but kept the floor at
91 and emitted byte 7 (raw 6,380,296, whole 97), changing observable behavior
at the same whole receipt.

The [paired counts](observed.tsv) sum every installer event in each phase.
Run the summarizer on the full log from the reproduction command to regenerate that table,
including unarmed roster visits.
The [compact baseline trace](observed.txt) and [skip trace](skip.txt) retain armed
installer and key counters, proof results, phase markers, receipts and test results.

## Candidate gates

A candidate that shares the existing readiness proof at this one computed-name
branch should retain the ordered installer whenever the certificate fails.
A paired run should demonstrate zero armed roster visits for the proved locked
cases and identical raw/gross receipts, exact-fuel admission, first one-short
refusal, name floors, and published output after private replay.
Reopen an accepted locked layout with duplicate or incomplete recorded names to
verify that fallback still runs, and retain the unlocked pending-method control.
General reflection, Promise, generic iterable acquisition and host relink remain
separate call sites.
