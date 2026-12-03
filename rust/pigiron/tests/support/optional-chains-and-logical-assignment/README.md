# Frozen profile 38 SQLite checkpoints

The [writer](write-v38.rs) produced these fixtures with the native profile 38
SQLite library from `b5401454a332b879b450719cfb3ec6a6a78b09d5`.
The library SHA-256 is
`46e2abe87bf994db76eb9202729336ed46107f518020b910abc024802f07f487`.

The [seed](v38-seed.js) suspends class definition after a private getter.
Settlement finishes the computed public method, stamps private state on the
shared native Map constructor, and emits `[1, 1, 12, 5]`.
The bare fixture emits `[42]` before resolving the guest promise.
Seed work is 161 credits on both tuples. Settlement consumes 561 and 1,794
credits on the bare and retained tuples respectively.

| SHA-256 | Bare | Retained |
| --- | --- | --- |
| Parked file | `72247f7cf83cd1218435a8f560d7186aeadeb73f19677c2d3b33c8cd24bf09e2` | `888cab983669f1cfc4ed378860234cf40116ebce4ee74c774dca6e7e5c9de2c0` |
| Parked points | `0feacc7a512f758ec39fa58265d5f4419dea195f260186530b4ebe256081cd49` | `d0045d611a9151357931353d3507121f804fd95569bd0c940ae432a0629b4b9a` |
| Settled points | `095bb84a12478d8c6a5a754ca718b110ff1b27a391e043930bf0d4cda602c15f` | `c54601ef3a77423f7780d714bede1053fa3f1181c5ffa714b62fa567fffafd3c` |

The points digest iterates space and key order. Each entry contributes its
one-byte space followed by the key and value, each prefixed by its own big-endian
u64 byte length.
