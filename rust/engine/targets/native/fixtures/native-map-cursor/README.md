# Live cursor controls

A separate GPT-6.2 Sol check author received only the six documents listed in
[packet.sha256](packet.sha256) and the direction to use the imported harness types.
The filesystem was shared. This is provisional evidence.
The [first submission](../../evidence/m4/red/cursor-first.rs.txt) had SHA-256
`4346d02c750a32f73421fd5283be538294008f8209d10e26f36bdddae178d409`.
The original interface omitted the guest calling convention and first ordinal.
Before seeing an implementation the author received three clarifications.

- Start at input 1 when the durable frontier is zero.
- Call `emit(new Uint8Array(bytes))`. The native binding supplies the tag.
- Isolate script lexical declarations across deliveries in one global environment.

The revised [checks](checks.rs) have SHA-256
`6686cee98a4ca2a3cd39481c85b8f5146b406a51527725cd642cf376168e8a2e`.
All seven cases retain their original expected guest outputs.
An ordinary JavaScript run in Node with jobs drained between inputs reproduced the
uninterrupted sequences and the expected suffix after omitting the aborted input.
It cannot check VM metering, persistence or replay.

Use a fresh paired resident and SQLite history for each case.
Import this module beside the existing M3 checks.
Compile its catalog with the initializer in the cursor registry.
Compare each input result and receipt between backends and close SQLite at every reopen.
Keep direct seek counters, malformed record tests and pre-effect fuel controls separate.
The frozen documents come from the graph's nodes, registries and decisions directories.
