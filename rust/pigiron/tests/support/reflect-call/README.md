# Frozen profile 34 SQLite checkpoints

The two parked databases were generated in an isolated copy of PigIron at
`fbe317ef4aa532550e7874d062f6e22bcfbf5d1e`, with native SQLite and the
`DerivedClasses` Script profile.
The writer did not contain profile 35.
Each image contains the admitted wire-2 artifacts and a suspended async frame.
The reader copies the original bytes into an empty temporary directory and replays without
recompiling or readmitting the scripts.

The generation used host compartment 1, endowment `out` with tag 35, and
[v34-seed.js](v34-seed.js) as the seed Script.
The bare image also admits `reply(41);` as its replay input.
The retained image enrolls lineage `[34; 32]`, retains the `reply` resolver at
origin compartment 1 with entropy `[34; 16]` and serial 1, then runs
`reply = undefined;`.
Both publish the head at revision `parked`.
An independent replay from each copy publishes revision `settled` and records
the outbox payload `[41, 1, 1, 1]`, with ordinal 0 and tag 35.
The payload observes the delivered value, old Reflect keys,
the saved `Reflect.ownKeys` identity and the inherited derived `new.target`.

| SHA-256 or fuel | Bare | Retained |
| --- | --- | --- |
| Parked SQLite file | `543513d7e87b397c4231b023bf51e4e02c4402d369fddd09ce095d62586a92b0` | `7c8c9058a82d720d04bf617e71450dcede31390adb259d5475e2a01e02120315` |
| Seed artifact | `afd5e0d33e13952009198404bad1270acaeb478d648bdb74c6a4a8db2b678edc` | Same |
| Other admitted artifact | `04fed93eda73a4092a8ef1860619033749feb4d97db71fc062c13a0eb093ca07` | `64614234324a07077d862b81b9e2e4122f7f9ad5afbd8afb0bc4181d0408f44d` |
| Settled point records | `a2704d7265bfe1d1d9413f2b80a644852ca8b6a7fe7e05b03110550ac44bdf2c` | `8584d82522e55f077228816f0c7fe5fe78838a3f539734bf95915151d4df5d61` |
| Seed Script fuel | 176 | 176 |
| Replay fuel | 330 | 1622 |

The sorted point-record digest frames each record as its one-byte table/space,
an unsigned 64-bit big-endian key length and the key, then an unsigned 64-bit
big-endian value length and the value.
The test checks publication and batches independently of that digest.
