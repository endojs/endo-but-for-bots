# Frozen profile 37 SQLite checkpoints

The [writer](write-v37.rs) was linked against the native SQLite Rust library used
to qualify public class elements at revision `b37c91039f209694d52d06612cecce472e1fd26f`.
The library SHA-256 was `65b356844131ed28d5f934275a77eb4774d6af9667e041ac7c3c08439c19a9e0`.

The [seed](v37-seed.js) parks on a computed field name after one field was discovered.
On settlement its static block exposes the constructor before throwing.
A fresh instance runs the recorded fields and arrow. The output is
`[1, 1, 7, 11, 18, 3]`. The bare delivery emits `[42]` first.
Both seed deliveries consume 167 credits. Settlement consumes 369 with direct
delivery and 1,743 with a retained resolver.

| SHA-256 | Bare | Retained |
| --- | --- | --- |
| SQLite file | `42a3313fef9b7a1944d269df5de46e8847bfc25721e17c930d33c6bd307b8e16` | `426dc80282b044c08965f17f14de9f5c279a9480a612e2c7b39e8ee7dd36a70b` |
| Parked points | `732427076cebff36ab5d265abbf146e45bc2b348554943934a1a31ce01e825c8` | `c6e178c2671bf71c272af5b2ba7b5d94d0cb175fa5f79e6377905b65ceaa6fe2` |
| Settled points | `ad36187529fbbff30c095f8f2d203d2e84b9f4f31b01b3eb1d572a585d990b75` | `0fc979b93c0a6a0fc64f67cd8f3d4695522128240746ff917404373ddf033785` |

The point digest sorts by space and key and appends the space byte, the key
and its big-endian u64 length prefix, then the value with the same length prefix.
