# Ordinary child-delivery control

The five complete root drivers are `seed.js`, `invoke.js`, `refusals.js`,
`authority.js`, and `second.js`.
`SHA256SUMS` pins their UTF-8 file bytes and the three mapped child sources.
`ordinary.json` pins the exact UTF-16LE root inputs and the code and symbol atoms emitted by
`native_aot_child_ordinary::compiled_atoms` using the ordinary strict Script compiler.
The control ran those atoms through the existing child-delivery boundary with a verified mapped
catalog and checked the SQLite predecessor, successor and independent two-grant history.

| Driver | Code bytes | Symbol bytes | Profile 3 | Raw fuel | Whole fuel | Dispatches |
| --- | ---: | ---: | --- | ---: | ---: | ---: |
| Seed | 909 | 231 | Incompatible | 27,509,528 | 419 | 378 |
| Invoke | 643 | 159 | Incompatible | 24,684,648 | 376 | 347 |
| Refusals | 835 | 139 | Incompatible | 26,593,336 | 405 | 382 |
| Authority | 812 | 151 | Incompatible | 38,990,640 | 594 | 558 |
| Second | 218 | 91 | Accepted | 8,013,216 | 122 | 104 |

The original profile-3 producer rejected the four exception-bearing roots before writing
an artifact and accepted the two-grant driver.
The frozen transcripts include every effect record in order and the attempted and last settled
fuel values from the one-short invocation.
The fuel receipts exclude cold verification and offline compilation.

The SQLite digests cover the ordered rows in `slot_pages`, `chunk_exts`, `small_sections`,
`page_edges`, `free_segs`, `edge_pairs`, and `side_tables`.
The encoding is compact UTF-8 JSON with SQLite blobs rendered as lowercase hex strings.
The `meta` table holds store tokens and publication data, which vary across histories and
bind the selected admission profile.
The runner separately checks the publication frontier and ordered effects, compares the final
uninterrupted and restarted state, and includes `meta` in its unchanged-state checks for refusals.
