# Manual review of the generated library

The library forbids unsafe Rust and depends directly on the already locked v18
metadata crate. It uses owned immutable arrays in private `OnceLock`s.
There are no environment, filesystem, guest, host call or persistence interfaces.
The first access reserves all identities before resolving the function prototype or
lifting linked rows. Each ID is either a v18 ID or one of the two private addition
variants. The private own-row storage supplies immutable slices to the graph,
which publishes only after constructing its identity, shape and global arrays.

The v19 lexical lookup compares canonical UTF-8 bytes. The implementation
compares property spelling by UTF-16 code units and only visits the selected
object's own descriptors. The v18 symbol registry and protected-name predicate are
reused, and the scalar slot lookup is a direct predecessor projection.
Optional accessor IDs and static global object IDs are lifted, while symbols and
all primitive payloads remain in their inherited representations.

Manifest metadata covers the native dispatch role and function identity only.
The profile-specific codec, Rust VM conversions, guest receiver and constructor
semantics, checkpoint admission and release selection have separate evidence.
