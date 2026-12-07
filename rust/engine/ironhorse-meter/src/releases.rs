//! Append-only release digest ledger. Never replace an existing release pin.
//! Change weights or charging points by appending a release and updating the
//! literal version pin and golden corpus in the same commit.
pub const PINNED: &[(&str, &str)] = &[
    (
        "ironhorse-meter-1",
        "1ec1bc1202e33d831db9a3218eb53fa0d7b1b2e321a68cba6419216d8a722819",
    ),
    (
        "ironhorse-meter-2",
        "21d596bd7d6c8545c3e3c21336ce26bef17ab0d85b7e2596c00dbfee2ca177f0",
    ),
    (
        "ironhorse-meter-3",
        "039b227725239e1da7f6c1c6be93b036a2c6582b2aab545e01bfd9d31c762490",
    ),
    // W2 changes admission/charging points, retaining the shared weights.
    (
        "ironhorse-meter-4",
        "039b227725239e1da7f6c1c6be93b036a2c6582b2aab545e01bfd9d31c762490",
    ),
    // Same weights, new compiler work reservation and refusal policy.
    (
        "ironhorse-meter-5",
        "039b227725239e1da7f6c1c6be93b036a2c6582b2aab545e01bfd9d31c762490",
    ),
    // A nullish for-in's own creation weight. The for-in enumerator follows
    // XS's per-level walk, which moves its per-key charges on a TypedArray
    // or String wrapper receiver, and intrinsic surface reached by a
    // program's walk moves what it charges.
    (
        "ironhorse-meter-6",
        "4d9abebe68c732f045097da41de323467d6403019a672eb1249521cd476601a5",
    ),
    // Same weights, new charging points: `ArrayBuffer.prototype.resize` and
    // `SharedArrayBuffer.prototype.grow` charge their new backing chunk as an
    // allocation, a buffer constructor's options object is read, and a
    // SharedArrayBuffer's `byteLength` is an accessor call on
    // `%SharedArrayBuffer.prototype%` rather than a free read.
    (
        "ironhorse-meter-7",
        "4d9abebe68c732f045097da41de323467d6403019a672eb1249521cd476601a5",
    ),
    // Same weights. Charging points move: a write to a primitive base runs
    // [[Set]], a definition flagged to name its anonymous function renames
    // it, dense array searches start at fromIndex, iteration and TypedArray
    // construction read @@iterator through the property protocol, Atomics
    // and `ArrayBuffer.prototype.concat` run where they halted, and the
    // compiler's spec departures emit different code.
    (
        "ironhorse-meter-8",
        "4d9abebe68c732f045097da41de323467d6403019a672eb1249521cd476601a5",
    ),
    // Same weights; new charging points in the Annex B and ES2024-and-later
    // built-ins XS ships, and programs that named them and halted now run.
    (
        "ironhorse-meter-9",
        "4d9abebe68c732f045097da41de323467d6403019a672eb1249521cd476601a5",
    ),
    // Same weights. A generic walk's read past 2^32 - 1 and an allocating
    // method's result define mint no property-key name per index: the walk
    // no longer pays a slot per name, and a result element is charged its
    // slot whether or not its index name exists.
    (
        "ironhorse-meter-10",
        "4d9abebe68c732f045097da41de323467d6403019a672eb1249521cd476601a5",
    ),
    // Same weights. The generic Array builtins' writes, deletes and reads
    // (`fill`, `reverse`, `splice`, `shift`, `unshift`, `push`, `pop`,
    // `copyWithin`, `sort`'s write-back), RegExp's match and replace reads
    // of an exec result, and `String.raw`'s segment reads mint no
    // property-key name per index: they no longer pay a slot per name, and
    // an index write takes the item path the `o[i] = v` opcode takes.
    (
        "ironhorse-meter-11",
        "4d9abebe68c732f045097da41de323467d6403019a672eb1249521cd476601a5",
    ),
];
