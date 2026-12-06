# Appending a program name to a durable realm

IronHorse assigns each property name a position in the realm's name table.
A compiled delivery can introduce a spelling the realm has never seen.
At `d319452f9`, introducing a single 13-byte spelling copied 3,375,957 bytes
in a realm containing 4,568 names.
At `3a46b3410`, the same operation copied 39 bytes.
Both builds used the same delivery profile and produced the same fuel receipts,
published output, name order and replay behavior in all 19 histories.

## What changed

When existing name IDs agree with their positions, the linker can append each new
spelling to its existing lookup tables and refresh the interpreter's cached special names.
The ordinary and native delivery linkers share this path.
Fresh, shared, exhausted and nonpositional tables retain their historical binding rules.
An existing readiness check determines whether the locked machine can advance its name
installation floor directly. An unlocked or insufficiently prepared machine can still
need the ordered installer.

## Work observed inside relink

The probe publishes 0, 512 or 4,096 extra names before linking a fixed program.
The largest fixture retains 1,125,306 spelling bytes across 4,568 names.
The table reports actual payload bytes passed to the owned name's clone and hash
implementations during one funded relink. The old and new builds agreed on memory and
reopened SQLite. The final column deliberately routes the new build through its old binder.

| Artifact and measured work | Before | After | Forced old binder |
| --- | ---: | ---: | ---: |
| One new spelling, bytes cloned | 3,375,957 | 39 | 3,375,957 |
| One new spelling, bytes hashed | 1,126,141 | 80 | 1,125,386 |
| Repeated new spelling and an unpaired surrogate, bytes cloned | 3,375,966 | 48 | 3,375,966 |
| Repeated new spelling and an unpaired surrogate, bytes hashed | 1,126,179 | 118 | 1,125,424 |

Known spellings caused zero deep copies in all three builds.
When the reverse table grew from 896 to 1,792 entries of capacity, the new build still
hashed 11,290 bytes across 904 calls. Appending a second new spelling with room available
hashed 83 bytes across eight calls. The forward vector can also move existing entries
when it grows. These counters exclude allocator traffic, borrowed hashing, publication
of the dirty name section and reconstruction on cold attachment.
They establish neither a worst-case work bound nor a latency bound.

The old build visited 822 intrinsic roster entries and 140 global entries on the first
relink with pending names. The prepared locked machine visited zero in the new build.
Bypassing readiness left the observed floor at 472 of 984 names immediately after that
relink. A later guest operation repaired the floor in this fixture.
A separate unlocked guest control detected an observable result of 7 where 31 was required.

## Receipts and coverage

At `3a46b3410` the [native gate archive](native-gates.tar.xz) records and verifies
126 delivery checks, 140 Map and collection checks and three hardening pilot checks.
The observation archive includes the 19 native release scenarios, deliberately altered runs,
independent VM and snapshot test logs, and two native Test262 comparisons.
All 300 selected property cases retained their classifications, including the 241 that
produced native completion receipts. The 59 selected strict typed-array constructor
files retained their outcomes and D1 and D2 receipts.
The default VM run passed 381 tests, the consensus VM run passed 409, and the
snapshot package passed 754. Seven native delivery integration tests also passed.
See the [measurements and regression logs](observations.tar.xz) and the
[strict property roster](../../strict-computed-keys/README.md).

## Reproduction

Use the initialized Moddable submodule, the XSnap bundles and the pinned Rust 1.91.1
toolchain. Provide a separate target directory for each build.
Both builds and the two modified runs below operate on disposable archives.
The [checker](verify.py) verifies receipts, replay, guest output and immediate floor
observations. The original baseline log predates the probe's additional postpublication
assertion about the persisted installation floor.

```sh
repo=$(git rev-parse --show-toplevel)
packet="$repo/rust/engine/targets/native/evidence/m3/positional-relink"
out=$(mktemp -d)
IH_RELINK_TARGET_DIR="$out/before" bash "$packet/run.sh" "$repo" baseline d319452f9 release > "$out/before.log" 2>&1
IH_RELINK_TARGET_DIR="$out/after" bash "$packet/run.sh" "$repo" candidate 3a46b3410 release > "$out/after.log" 2>&1
binary=$(sed -n 's/^.*Running tests\/relink_history_probe.rs (\(.*\))$/\1/p' "$out/after.log")
IH_RELINK_FORCE_REBIND=1 "$binary" --nocapture --test-threads=1 > "$out/rebind.log" 2>&1
IH_RELINK_SKIP_INSTALL=1 "$binary" --nocapture --test-threads=1 > "$out/skip.log" 2>&1
python3 -B "$packet/verify.py" "$out/before.log" "$out/after.log" "$out/rebind.log" "$out/skip.log"
```
