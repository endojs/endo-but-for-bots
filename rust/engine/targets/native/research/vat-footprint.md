# Persistent footprint of a small Ironhorse vat

An unlabeled worker that has never woken has no heap file.
The real daemon adds 282 bytes to its shared `hub.json` per such worker in this setup.
A booted worker with zero OCapN deliveries publishes a private SQLite heap on first sleep.
The independently booted empty images measured here occupied 12,550,144 or 12,611,584 bytes each.
There is significant byte overlap across the images, but the current store publishes a separate
stable file for each vat and retains different runtime state inside those files.

## Setup

The experiment used macOS 26.6.2 on arm64, Node v22.23.4, the real Thixotrope daemon and
filesystem store, native Ironhorse release subprocesses, and a netlayer stub without sockets or
peers.
All cross-vat messages in the experiment passed through the local daemon's real OCapN hub.
The engine used the default limits and the `sequenced-hub-outbox-incremental-v2` protocol.
The three cases used fresh state directories, with idle sleep and cadence checkpointing disabled.
The two restart cases stopped the daemon normally, exited Node, and opened the same state
in a separate Node process.

The measured checkout's HEAD was `4a957c5859b40001b1b1a1e135758483faa42b52`.
Its boot bundle included the then-uncommitted text decoder update now in
`d1200ecfdd9d6ccfeabd8267bb283156f2613b33`.
The retained release worker and both bundles still matched the measured hashes after that commit.
Both bundles were also regenerated from the committed sources into scratch and matched byte for
byte.
The native worker is identified by the retained executable's digest.
The harness hashes the artifacts before and after every phase.

| Artifact | Bytes | SHA-256 |
| --- | ---: | --- |
| `target/release/thixotrope-ironhorse-worker` | 11,670,000 | `0f71b864bf8253bb63e44e384b7e9647d7a7067ab052f2e45d5e508fddfc377c` |
| `packages/thixotrope/dist-ironhorse/boot.js` | 595,662 | `2832dd3dc3f1cb731432725580298540c21a6f9c0c852b8ade61ea3f287bb3b4` |
| `packages/thixotrope/dist-ironhorse/worker-peer.js` | 1,473,697 | `8b125af6c464254944a965311cae763c4f5d933513005b70c69f07b4d3f573dd` |

A directory walk measured apparent regular-file bytes and listed SQLite auxiliaries separately.
The original captures used the store's journal reader, which can sync or repair on its first read.
A rerun that counted frames directly from the journal file reproduced the empty heap sizes,
installed attenuator's journal measurements, and five-page increase in occupied SQLite pages.
SQLite queries ran read-only against byte copies of the closed stable databases in scratch space.
The daemon's checkpoint files had no WAL or shared-memory sidecar at the time of these copies.
Occupied SQLite pages are `page_count - freelist_count`, which includes SQLite overhead and
unused space within pages.
The BLOB sums below omit non-BLOB fields and SQLite row and index overhead.
These are storage measurements with no inference about filesystem allocation, RAM, I/O writes,
or semantic heap liveness.
The counts describe this native macOS run and its artifact hashes.
Other platforms, builds, and SQLite versions were outside the experiment.

## Empty allocation and empty boot

| Observation | Daemon without vats | Two allocated, asleep | After first explicit wake | After first sleep |
| --- | ---: | ---: | ---: | ---: |
| `hub.json` bytes | 342 | 906 | 906 | 906 |
| Hub sessions including endpoint | 1 | 3 | 3 | 3 |
| Hub refs, publications, gifts | 0 each | 0 each | 0 each | 0 each |
| Vat metadata file bytes per vat | none | none | none | 174 |
| Vat `tables.json` and journal | absent | absent | absent | absent |
| Disposable heap per vat | none | none | 4,096 B main + 152,472 B WAL | removed |
| Published SQLite per vat | none | none | none | 12,550,144 B and 12,611,584 B |

The shared runtime directory held one copy of each pinned artifact, 13,739,359 bytes total.
The daemon's `runtime.json` was 404 bytes, its endpoint `tables.json` was 18 bytes, and its
lock files were zero-length.
The worker directories and the per-vat hub session row already existed at allocation.
Calling `sleep()` before the first `wake()` left both vats unbooted.
The harness then logged one `t: 'init'` and zero `t: 'f'` deliveries per independent vat.
Both first sleeps published cut 0, outbound base 0 and hub delivery 0 with separate stable refs.
A same-daemon wake and sleep and a later wake and sleep after daemon restart left each
file SHA-256, ref, token and cut unchanged.
Restart itself started neither worker, and the explicit restart wakes reopened the saved
SQLite files with no second init or framed deliveries.

The two databases in the table had 3,064 and 3,079 pages of 4,096 bytes, respectively, with no
SQLite freelist pages.
Another uncoupled empty pair and the pristine attenuator and control pair both gave 3,064 pages
per vat with the same runtime artifacts.
Comparing primary-keyed rows in the two databases from the table gave the following counts.

| SQLite table | Rows A | Rows B | Identical rows | Changed rows | Added in B |
| --- | ---: | ---: | ---: | ---: | ---: |
| `slot_pages` | 679 | 679 | 549 | 130 | 0 |
| `chunk_exts` | 103 | 104 | 83 | 20 | 1 |
| `small_sections` | 34 | 34 | 27 | 7 | 0 |
| `free_segs` | 35 | 35 | 35 | 0 | 0 |
| `page_edges` | 679 | 679 | 679 | 0 | 0 |
| `edge_pairs` | 5,787 | 5,787 | 5,787 | 0 | 0 |
| `meta` | 2 | 2 | 1 | 1 | 0 |
| `side_tables` and legacy `small_state` | 0 | 0 | 0 | 0 | 0 |

A second pair had 18 changed chunk rows with the same 103 extent keys in both databases.
The worker's pipe boot derives identities from the vat ID in
[`pipe-network.js`](../../../../../packages/thixotrope/src/net/pipe-network.js), and the initial
stable ref incorporates that heap's first reserved checkpoint token in
[`ironhorse-engine.js`](../../../../../packages/thixotrope/src/ironhorse/ironhorse-engine.js).
The experiment compares current keyed encoding and does not isolate which inputs caused individual
row differences.
[Direct worker measurements](empty-heap.md) isolate the pre-init and initialized stages.
The measurements give a baseline for evaluating a shared boot image or a representation that can
recreate default vat state, with vat identity and durable routing state still supplied per vat.

## No-op evaluation and revocable attenuator

The no-op control woke and slept an empty worker, then called `evaluate('undefined')` and slept it
again.
Even this expression needs a bootstrap shell fetch and an evaluation.
The host delivered two frames, and the resulting heap advanced to cut 2 with four outbound frames.
The live journal was 289 bytes and fell to 11 bytes with zero remaining frames after sleep.
The hub gained two vat-origin object refs, two promise refs and no publications or vat-facing
imports.
The expression returns a primitive, and the delivery path persists changes to the peer and hub
state.
A zero cut, zero outbound base and an observed boot-only trace identify the pristine control.

The attenuator vat imported a provider object from a separate worker and forwarded integers from
0 through 9 using `E(source).next(value)`.
It exposed separate client and revoker facets and stored one closure Boolean for revocation.
The valid call `next(5)` returned 6, and `next(10)` rejected.
After `revoke()`, `next(5)` rejected with `attenuator revoked` after sleep and after restart.
The post-restart lookup used the persisted client publication, and the provider's counter
confirmed one `next` invocation in total.
The empty control in this directory went through matched explicit wake and sleep cycles.

| Sleeping vat or phase | SQLite bytes | Occupied pages | SQLite free pages | Vat metadata / journal bytes | Hub file bytes for whole case |
| --- | ---: | ---: | ---: | ---: | ---: |
| No-op vat before evaluation | 12,550,144 | 3,064 | 0 | 174 / absent | 624 |
| No-op vat after evaluation | 13,594,624 | 3,067 | 252 | 174 / 11 | 1,745 |
| Pristine attenuator alongside provider and control | 12,550,144 | 3,064 | 0 | 174 / absent | 2,691 |
| Attenuator installed | 13,606,912 | 3,069 | 253 | 174 / 11 | 4,269 |
| Forwarded and slept | 13,606,912 | 3,069 | 253 | 175 / 11 | 4,841 |
| Revoked and slept | 13,606,912 | 3,069 | 253 | 175 / 11 | 4,271 |
| Rejected after sleep, then reslept | 13,606,912 | 3,069 | 253 | 177 / 12 | 4,558 |
| Rejected after restart, then reslept | 13,606,912 | 3,069 | 253 | 177 / 12 | 5,602 |

The attenuator used 1,056,768 more apparent SQLite bytes than the matched empty control, of which
1,036,288 bytes were SQLite freelist pages.
The difference was five occupied pages, or 20,480 bytes, and 4,451 additional BLOB bytes at
install versus the same vat's pristine state.
The no-op evaluation added three occupied pages and 1,992 BLOB bytes versus its own pristine state.
Whole keyed BLOB values in changed or added rows totalled 7,858,084 bytes from pristine to
installed in the same vat, including 206 slot pages and 84 chunk extents.
From the forwarded checkpoint to the revoked checkpoint, the respective whole values totalled
1,464,371 bytes while occupied SQLite pages stayed flat.
A rerun after the decoder commit started the attenuator from a 3,079-page pristine file and also
added five occupied pages at install.
Its whole-row BLOB totals were 8,099,264 bytes at install and 1,464,371 bytes at revoke.
These sums include entire BLOB columns, including section hashes, whenever the row changed.
They account for shell and peer activity and describe stored row granularity.
The minimal overlay, changed bytes within each value and actual write volume require separate
measurements.

The installed attenuator had one hub-facing object import from the provider and four live
vat-origin object refs for the bootstrap, shell, client and revoker.
Two promise refs originated at the attenuator after install and after revocation, and there were
three after forwarding and at the final restart capture.
These are the hub's observed routing rows.
The attenuator had no per-vat `tables.json` and retained its provider reference after revocation.
The installed live journal was 933 bytes with two frames, falling to 11 bytes with no pending
frames after checkpointing.
The provider had its own heap, journal and metadata, excluded from the attenuator's vat sizes.
The hub changes include both vats, the endpoint and the two locator publications.
The peer's internal tables and closure live inside each worker heap, whose rows were inspected
as encoded values instead of counting the JavaScript maps inside those BLOBs.

## Reproduce

The optional [research harness](measure-vat-footprint.mjs) expects an installed checkout and
build outputs from `cargo build --release -p thixotrope-ironhorse-worker` and
`corepack yarn workspace @endo/thixotrope build:ironhorse-bundles`.
With those outputs already present, run the following from the checkout root with Node 22.13 or
later for `node:sqlite`.
The harness resolves its `@endo` imports through the checkout's installed Thixotrope workspace.
It writes the logs, receipts, daemon state and inspection copies only under the fresh directory
printed at the end.
The logs and receipts contain generated fixture IDs and locators.
Each `create` needs a fresh scenario directory.
Each `restart` checks the creation receipt and its directory identity before opening the store.

```sh
repo=$PWD
scratch=$(mktemp -d /tmp/ironhorse-vat-footprint.XXXXXX)
ln -s "$repo/packages/thixotrope/node_modules" "$scratch/node_modules"
cp "$repo/rust/engine/targets/native/research/measure-vat-footprint.mjs" "$scratch/measure.mjs"
for scenario in empty noop attenuator; do
  node "$scratch/measure.mjs" "$repo" "$scratch" "$scenario" create \
    > "$scratch/$scenario-create.jsonl" || exit
  if [ "$scenario" != noop ]; then
    node "$scratch/measure.mjs" "$repo" "$scratch" "$scenario" restart \
      > "$scratch/$scenario-restart.jsonl" || exit
  fi
done
printf '%s\n' "$scratch"
```
