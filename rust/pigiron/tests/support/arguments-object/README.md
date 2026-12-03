# Frozen profile 35 SQLite checkpoints

The fixtures use the frozen profile 35 release source overlay on repository revision
`2ca997305e1b04fd35f82985e3ff0bc8933ef877`.
The freeze records SHA-256
`edb03d7c0beb121b318a6dd961bedd1de90a4579ef063e4622f93e369f0cfbef`
for its 229-entry engine-input manifest and
`f5b95fdab3bec3fbdb5a927e42884c86165a9dfafc7210bac1f50353c9931c49`
for its native SQLite checkpoint host.
All 229 input hashes matched the frozen source.
The companion host's Reflect control measured setup, settlement, verification and
retained settlement work of 194, 145, 57 and 832, respectively.

A disposable copy of the frozen source built a native SQLite integration driver with
the writer limited to profile 35.
The driver installed and ran [v35-seed.js](v35-seed.js) in compartment 1 with the
byte output endowment `out` at tag 36.
The bare fixture also installs `out(new Uint8Array([13])); reply(41);`.
The retained fixture enrolls lineage `[36; 32]`, retains `reply` at origin 1 with
entropy `[36; 16]` and serial 1, and installs and runs `reply = undefined;`.
The writer committed both images at revision `parked` and closed SQLite.
The replay reader copies the untouched parked database and uses only its existing
admission or recovered pin.

An independent replay in the frozen writer established the settled batch payload
`[41,5,1,1,1,1,1,1,1,1,1,1,7]`.
The payload checks the reply and formal, identity of the saved object through both an arrow
and the restored activation, enumerable length, absent callee and iterator, plain Object branding,
the shared Function.prototype thrower edges, saved Reflect.apply identity, and Reflect.construct.
The bare batch begins with a separate payload `[13]`.

| SHA-256 or fuel | Bare | Retained |
| --- | --- | --- |
| Parked SQLite file | `bfd583cd64430b8e4424f6ea89654a491da50b5a5df0780c4a2b4426e06311de` | `a2f85aadda260e5b6a31f4f8aabb7a09ba52842585df4c130941eb9e54f5b77c` |
| Seed artifact | `8f434dbe70a8d1303f6774243534498cddc670f12dc44a23a2f5a8973b32c65f` | Same |
| Other admitted artifact | `a84fe745179dea9e22634cbfb2270339c01b214ce28e43a85a2fae86a23d4bf3` | `d03f79ffb1ed4d8334d324921606a0c0685f874caaa4c6de9be8f7bc890eda93` |
| Parked point records | `6f2126b60a02b95bd31eb2dd6e978dfbde266eb1c31aba62b5c1283989d793cd` | `1e0be3a4c11edaaa38cfe744ec3db8e65572253dd3046bb025d9e85435dd1195` |
| Settled point records | `b706790af51ebd5a66ed6b94ef729ddec7d7c2a4717439d65d33d2c2a5a8c57a` | `ecaa9a91b25e1e066cfe51ca6ce2bae0eb19ee3a3e967de97bcc7af15d805d68` |
| Seed Script work | 144 | 144 |
| Replay work | 387 | 2219 |

The point digest sorts by space and key.
Each record contributes one space byte, its key length as a big-endian unsigned
64-bit integer and its key, then its value length in the same form and its value.
Publication, output records and exact work are checked separately.
