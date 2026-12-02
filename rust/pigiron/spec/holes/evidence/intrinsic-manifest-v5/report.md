# Promise intrinsic metadata review

The original eight checks passed against the independently generated unit.
The adversarial run applied [72 semantic mutations](semantic-mutants.json) to that unit.
The generic operators generated zero applicable mutations.
The [first campaign](before-port.json) rejected 48 variants.
Independent comparisons classified 22 survivors as check gaps and two as equivalent.
The [individual verdicts](independent-verdicts.txt) record the baseline and all 22
gap witnesses before their checks entered the unit.

Three checks were copied byte-for-byte from the [independent suite](adv-exact-metadata-queries.rs).
All eleven checks passed on the original implementation.
The [post-port campaign](../../../../gen/intrinsic-manifest-v5/mutation.json) rejected
70 variants and produced zero invalid results or timeouts.
An independent reviewer checked the requirement and killing assertion for all six
name variants, six own-key variants and ten global or symbol lookup variants.

- V5S10 reverses the order in which two distinct names enter the metadata table.
  Sorting by unique canonical name produces the same final rows and enumeration order.
- V5S69 trims the strings inherited from v4. The reviewer enumerated all 117 predecessor
  objects and the initial globals. Trimming preserved all 118 string values examined.

The crate declares no features and directly depends on the reviewed v4 crate.
Cargo 1.91.1 used the generated Cargo.lock and rustc 1.91.1 (ed61e7d7e).
The SHA-256 of the predecessor unit lock was
`92e5886995c75ff09f037a0b6365371d4a9087bfe9a9cf390e5c0fa2153e4ff7`.
Run the campaign from the PigIron directory.

```sh
node .specgraph/workflow/tools/specgraph.ts --root . mutate intrinsic-manifest-v5 \
  --jobs 3 --extra spec/holes/evidence/intrinsic-manifest-v5/semantic-mutants.json --rerun
```

The linked WASI probe in the generated check also ran in real Chrome.
It inspected the linked imports, instantiated the module, called `_start` and reported
`PIGIRON_V5_WASI_BROWSER_OK`.
Its only host imports were `fd_write`, `environ_get`, `environ_sizes_get` and `proc_exit`.
The probe Rust source had SHA-256
`9b8edb60dbda8def9879c2150eecc8313ae7b2b28b452c346193c2f025e6fa94`.
The HTML fixture with its embedded Wasm had SHA-256
`c99db07e341b01719bdb4d59aa05c30414dad49d6d38b90878a4b449968aea9b`.
