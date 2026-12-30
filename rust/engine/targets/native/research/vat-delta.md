# Offline checkpoint deltas for a revocable forwarder

Two native daemon runs measured the storage needed to reconstruct the exact SQLite image of a
revocable forwarder from a closed base image.
With a base from the same vat's first sleep, the smallest of the tested install deltas was
548,318–550,598 B using XZ-compressed 512 B literals.
A standalone XZ-compressed installed image was 3,813,070–3,813,354 B.
The installed file length grew by 1,052,672–1,056,768 B, including 253 SQLite freelist pages.
The forwarded-to-revoked delta was 48,058–48,694 B even though the file length stayed flat.
Retaining the installed delta and its private compressed pristine base together would cost
4,395,644 B in run A and 4,397,616 B in run B, more than the standalone installed image.
[Daemon footprint and workload](vat-footprint.md#no-op-evaluation-and-revocable-attenuator)

## Captures

Both runs used macOS 26.6.2 on arm64, Node 22.23.4, and checkpoint checkout
`af014e7f49045a29e487e1d9e5cfcbacf79478cf` with the [recorded release artifact
digests](vat-footprint.md#setup).
A disposable copy of the daemon harness saved the same stable SQLite file after successive
sleeps with input cuts 0, 2, 7 and 9.
The harness verified worker identity, sleeping state and the absence of WAL and shared-memory
sidecars as it captured the files.
The captures had no rollback journals, which the measurement script now checks at capture time.
An independently initialized, zero-delivery control vat provided a different-vat base.
Its SQLite image stayed byte-identical throughout each run.
The tables identify runs by letter and omit private vat IDs, file digests and locators.

| State | Cut | Run A SQLite bytes | Run B SQLite bytes | Free pages | Vat metadata / journal bytes |
| --- | ---: | ---: | ---: | ---: | ---: |
| Pristine | 0 | 12,550,144 | 12,550,144 | 0 | 174 / absent |
| Installed | 2 | 13,606,912 | 13,602,816 | 253 | 174 / 11 |
| Forwarded | 7 | 13,606,912 | 13,602,816 | 253 | 175 / 11 |
| Revoked | 9 | 13,606,912 | 13,602,816 | 253 | 175 / 11 |

The pristine image occupied 3,064 SQLite pages.
The installed image occupied 3,069 pages in run A and 3,068 in run B after subtracting the
freelist pages.
The provider ran in its own vat with its own heap.
The shared hub file grew from 2,691 B at the pristine stage to 4,269 B at install and 4,271 B at
revoke across the whole scenario.
The sizes below measure encodings of the attenuator's heap only.

## Format and byte counts

Each compressed stream includes the codec's normal framing.
The experiment used Python 3.15.0 with zlib 1.2.12 at level 9 and XZ 5.8.4 at preset 6.
A full image has a 46 B envelope containing a magic and format marker, codec and encoding
selectors, target length and SHA-256 digest.
A delta adds the base length and SHA-256 digest for an 86 B envelope.
It truncates or zero-pads the base to the target length before applying index-aligned changes.
The XOR payload consists of one byte per target byte, including zeros.
A literal payload contains block size and record count in an 8 B header followed by a 4 B
block number and the target bytes for each changed block in offset order.
Both indices and literal bytes pass through the compressor.
For the run A install, the indices before compression occupy 3,212 B for 4 KiB pages,
18,432 B for 512 B blocks and 67,880 B for 128 B blocks, including the 8 B header.
These bytes and the envelopes are included in the package sizes.
The existing daemon metadata and journal remain separate, as do any future recipe or
publication records and retained base copies.

### XZ-6 package bytes

| Run | Base → target | Full | Pages | 512 B blocks | 128 B blocks | XOR |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| A | Pristine → installed | 3,813,354 | 740,790 | 548,318 | 566,974 | 691,746 |
| A | Pristine → forwarded | 3,813,706 | 742,118 | 553,322 | 572,050 | 767,154 |
| A | Pristine → revoked | 3,813,430 | 743,550 | 552,978 | 573,298 | 768,826 |
| A | Installed → forwarded | 3,813,706 | 80,774 | 67,154 | 70,794 | 159,514 |
| A | Forwarded → revoked | 3,813,430 | 61,758 | 48,058 | 50,062 | 70,546 |
| A | Control → pristine | 3,847,326 | 378,610 | 353,050 | 358,406 | 831,810 |
| A | Control → installed | 3,813,354 | 1,036,718 | 870,210 | 902,114 | 1,514,294 |
| A | Control → revoked | 3,813,430 | 1,037,782 | 873,938 | 907,866 | 1,590,062 |
| B | Pristine → installed | 3,813,070 | 744,494 | 550,598 | 567,042 | 694,246 |
| B | Pristine → forwarded | 3,814,226 | 745,946 | 555,250 | 574,426 | 768,278 |
| B | Pristine → revoked | 3,814,974 | 745,930 | 555,386 | 575,362 | 770,602 |
| B | Installed → forwarded | 3,814,226 | 79,614 | 67,450 | 70,762 | 159,358 |
| B | Forwarded → revoked | 3,814,974 | 61,078 | 48,694 | 50,574 | 72,478 |
| B | Control → pristine | 3,847,018 | 389,802 | 359,234 | 363,146 | 819,426 |
| B | Control → installed | 3,813,070 | 1,035,954 | 869,738 | 900,750 | 1,496,214 |
| B | Control → revoked | 3,814,974 | 1,037,210 | 872,798 | 907,126 | 1,569,298 |

### zlib-9 package bytes in run A

| Base → target | Full | Pages | 512 B blocks | 128 B blocks | XOR |
| --- | ---: | ---: | ---: | ---: | ---: |
| Pristine → installed | 5,314,859 | 1,032,358 | 783,156 | 794,586 | 905,216 |
| Pristine → forwarded | 5,285,539 | 1,054,140 | 806,233 | 820,704 | 998,916 |
| Pristine → revoked | 5,288,398 | 1,057,309 | 809,622 | 825,265 | 999,107 |
| Installed → forwarded | 5,285,539 | 154,996 | 124,172 | 123,165 | 224,600 |
| Forwarded → revoked | 5,288,398 | 114,018 | 87,398 | 84,070 | 114,951 |
| Control → pristine | 5,016,071 | 601,475 | 546,421 | 554,899 | 885,916 |
| Control → installed | 5,314,859 | 1,541,568 | 1,303,262 | 1,337,376 | 1,767,559 |
| Control → revoked | 5,288,398 | 1,552,345 | 1,320,098 | 1,359,368 | 1,863,116 |

Every measured package decoded to a byte-for-byte copy of its known target after the decoder
checked the relevant lengths and digests.
For the smallest delta in each comparison, the decoder rejected a missing base, an altered
same-length base, a one-bit error in the compressed payload and a stream truncated by one byte.

The comparison between the pristine subject and its control changed 435 pages in run A
and 443 in run B.
The aligned differences include SQLite structure and reusable space.
In the install comparison, 801 pages in run A and 815 in run B differed from the zero-padded
pristine base.
The aligned XOR payload had 1,540,005 and 1,542,098 nonzero bytes, respectively.
The same-vat base was the previously captured SQLite file.
An earlier pre-init replay produced 13,582,336-byte images and different checkpoint epochs and
tokens, so those files would fail the length and digest checks against these 12,550,144-byte
bases.
An exact recipe for these bases remains unmeasured.
[Pre-init trials](empty-heap.md#replaying-init-from-a-pre-init-checkpoint)

## One reference across both runs

The experiment also used the exact same run A control as the byte-level base for targets
from both independent runs.
Its full XZ archive is 3,846,774 B once, including the envelope.

| Target | Run A 512 B block delta | Run B 512 B block delta |
| --- | ---: | ---: |
| Pristine | 353,050 | 359,234 |
| Installed | 870,210 | 871,702 |
| Revoked | 873,938 | 874,478 |

The shared reference plus both installed deltas totals 5,588,686 B, compared with
7,626,424 B for two standalone compressed installed images.
Each reconstructed target has its own bytes, including its own vat identity and metadata.
The result measures sharing a physical reference for decoding.
An immutable synthetic reference usable across other builds and vats remains to be tested.

## Reopening a decoded checkpoint

Run B took a further checkpoint at cut 11 after checking that the revoked client rejected
following sleep.
The journal at that cut had an empty suffix and a 12 B header.
After orderly daemon shutdown, the smallest delta from that vat's cut-0 checkpoint
reconstructed the 13,602,816 B cut-11 image exactly.
The post-shutdown delta was 555,322 B with XZ-compressed 512 B literals.
The restart test copied the closed daemon state, replaced the attenuator's SQLite file in the
duplicate with the decoded file, and restarted the real daemon.
The harness reopened the existing client publication, verified `attenuator revoked` on a call,
and checked that the provider still reported exactly one successful invocation.
The test used the current publication metadata and a complete SQLite file at restart.
It exercises an orderly reopen.
The package digests verify that the base and decoded bytes match the package.
Selecting the current cut after a crash would still require binding the expected target to
the durable publication record.
Delta publication, recovery after interrupted writes, base retention, wake cost and allocated
filesystem blocks remain unmeasured.

## Reproduce

Use the [daemon harness's build prerequisites](vat-footprint.md#reproduce) and run from the
checkout root.
The [offline measurement script](measure-vat-delta.py) uses Python's standard library.
Keep the scratch directory private because SQLite copies and daemon logs contain fixture
state and locators.
The measurement prints counts without writing the compressed packages.
Another fixture run from these commands began at a 3,079-page pristine checkpoint.
Its install delta was 556,930 B with XZ-compressed 512 B literals, and its standalone XZ
installed image was 3,814,850 B.
Against that run's independently initialized control, the install and revoked deltas were
946,290 B and 946,746 B, respectively, using the same encoding.
The orderly restart of the reconstructed third fixture also preserved revocation.

```sh
repo=$PWD
research=$repo/rust/engine/targets/native/research
scratch=$(mktemp -d /tmp/ironhorse-vat-footprint.XXXXXX)
mkdir -m 700 "$scratch/closed"
ln -s "$repo/packages/thixotrope/node_modules" "$scratch/node_modules"
python3 "$research/measure-vat-delta.py" prepare-capture \
  "$research/measure-vat-footprint.mjs" "$scratch/measure.mjs"
node "$scratch/measure.mjs" "$repo" "$scratch" attenuator create \
  > "$scratch/attenuator-create.jsonl" || exit
while read -r before after; do
  printf '%s to %s\n' "$before" "$after"
  python3 "$research/measure-vat-delta.py" pair \
    "$scratch/closed/$before.sqlite" "$scratch/closed/$after.sqlite" || exit
done <<'PAIRS'
attenuator-pristine attenuator-installed
attenuator-pristine attenuator-forwarded
attenuator-pristine attenuator-revoked
attenuator-installed attenuator-forwarded
attenuator-forwarded attenuator-revoked
control-pristine attenuator-pristine
control-pristine attenuator-installed
control-pristine attenuator-revoked
PAIRS
```

To compare one reference across independent runs, repeat the setup with a new scratch directory
and use the first run's `control-pristine.sqlite` as the base for each run.

To verify a restart with the decoded file, run the following using the stopped fixture above.
The duplicate has its own filesystem identity, which the fixture receipt records.
The replacement preserves the recorded stable ref, token and cut.

```sh
duplicate=$(mktemp -d /tmp/ironhorse-vat-footprint.XXXXXX)
python3 "$research/measure-vat-delta.py" pair \
  "$scratch/closed/attenuator-pristine.sqlite" \
  "$scratch/closed/attenuator-shutdown.sqlite" \
  --restore "$duplicate/decoded.sqlite" || exit
ln -s "$repo/packages/thixotrope/node_modules" "$duplicate/node_modules"
python3 - "$scratch" "$duplicate" <<'PY' || exit
import json
import os
from pathlib import Path
import shutil
import sys

source, duplicate = map(Path, sys.argv[1:])
state = duplicate / "attenuator"
shutil.copytree(source / "attenuator", state)
receipt = json.loads((source / "attenuator.json").read_text())
ref = receipt["snapshots"]["attenuator"]["ref"]
snapshot = state / "heaps" / "snapshots" / f"{ref}.sqlite"
decoded = duplicate / "decoded.sqlite"
assert snapshot.read_bytes() == decoded.read_bytes()
for suffix in ("-wal", "-shm", "-journal"):
    assert not snapshot.with_name(snapshot.name + suffix).exists()
decoded.replace(snapshot)
info = state.stat()
receipt["stateKey"] = f"{info.st_dev}:{info.st_ino}"
fd = os.open(duplicate / "attenuator.json", os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
with os.fdopen(fd, "w") as stream:
    json.dump(receipt, stream)
PY
cp "$research/measure-vat-footprint.mjs" "$duplicate/restart.mjs"
node "$duplicate/restart.mjs" "$repo" "$duplicate" attenuator restart \
  > "$duplicate/attenuator-restart.jsonl" || exit
```
