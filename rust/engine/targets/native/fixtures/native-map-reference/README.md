# Map reference controls

A GPT-6.2 Sol check author received only the seven documents listed in
[packet.sha256](packet.sha256) plus harness import and submission instructions.
The author verified all packet hashes and ran no candidate probes.
The filesystem was shared, so this is provisional evidence.
The [original checks](checks.rs) have SHA-256
`ab2160fbdc5691e31021d4d79d5919c22e9e4c1f8d188ce812aa682561a65edf`.

Run each case against a fresh resident and SQLite history.
Compile the named scripts with the seed in the [reference contract][contract].
Compare every attempted delivery and receipt, including the underfunded suffix.
Close the SQLite connection at every reopen.

[contract]: ../../../../spec/registries/native-map-reference-publication.md
