# Number power numerical qualification

The closed Number power unit was exercised on native Darwin arm64 first.
Browser WebAssembly provided a secondary cross-target check of the same bytes.
Both builds used Rust 1.91.1 (`ed61e7d7e242494fb7057f2657300d9e77bb4fcb`,
LLVM 21.1.2). The comparison used the public `exponentiate(u64, u64) -> u64`
entry point and treated every differing bit as a mismatch.

| Execution | Corpus rows | Bit mismatches |
| --- | ---: | ---: |
| Native Rust, `aarch64-apple-darwin` | 80,219 | 0 |
| Rust `wasm32-wasip1`, HeadlessChrome 158.0.0.0 | 80,219 | 0 |
| Independent native review, original P5 | 1,300,000 | 8 |
| Independent native review, corrected P5 | 1,300,000 | 0 |

The [optimized native linkage inspection](native-linkage.json) records the exact kernel
object, its undefined symbols and the imports of the linked qualification executable.
The [browser kernel call graph](browser-linkage.json) records one direct call from the
classifier to the finite power function. Both have zero imported or indirect calls.
The [native receipt](native-cross.json) and [Chromium receipt](wasm-chromium.json)
record the first mismatch index as null. The actual native executable had SHA-256
`f1499b7fd559291d5c17e9d85bada8ea336302905adeb0db38367cf0519618dd`.
The actual browser Wasm had SHA-256
`64c90e990cdebea3f8fbb0e38b778093937853c024208d77ebac9850a5b2be38`.
The reviewed Rust source hashes were
`303d5dcf08b62e61b5cbf6903d1df2c7652a3f92be665c80136e9b4e6e260f2e` before P5 and
`babd5f1849b9837fcbc6153441e9898ffe700886bd4603b25eb558abcb3e45e4` after P5.

## Corpus and oracle provenance

The 80,219 rows comprise 211 blind triples, the eight independent P5 witnesses,
and 80,000 additional finite triples. Each binary row contains three big-endian
64-bit words in base, exponent, expected result order. The blind triples use the
contract's classification and specified finite rows, directed reduction, rounding
and scaling boundaries, a fixed sample, and the first 24 input pairs from
CORE-MATH's `pow.wc`. The larger sample interleaves half powers and exact exits,
exponents near scaling transitions, near-one bases and raw exponent encodings.
The [211 blind triples](replay/vectors.txt) also serve as the MPFR input.
The [seeded generators](replay) use Python 3.15.0 and seeds
`0xdcc0b400b856fd2b` (blind triples), `0x50494749524F4E` (additional finite triples)
and `0x235a5e650c039217` (independent native review).

The two C oracles separately adapt Netlib's published fdlibm for explicit word
access and unsigned scaling shifts. The blind oracle compiles the original P5
decimal spelling. The independent oracle was built once from the decimal
spelling and once with the binary64 hexadecimal literal supplied by the
annotation. The independent builds emit byte-identical corpora. The independent
generator samples reduction transitions, ranges around one, the overflow and
subnormal cutoffs, and arbitrary positive finite bases. The
[eight witness rows](initial-mismatches.txt) record expected C and actual original
Rust results in that order. The C drivers check round-to-nearest and gradual
underflow on entry. Replay uses Apple Clang 21.0.0 (clang-2100.3.34.2) with binary64
evaluation, no contraction, no fast math and no builtin substitution. The blind
build also enables undefined behavior sanitization. The +0.5 branch uses the
target's binary64 square root. The fdlibm square root source is pinned for review.

| Input or intermediate | SHA-256 |
| --- | --- |
| [fdlibm e_pow.c 1.5](https://netlib.org/fdlibm/e_pow.c) | `763b86baa63eb3518b43f7f3e44e5ed10992b62650f4a45c3a2ea6015e6d5122` |
| [fdlibm s_scalbn.c 1.3](https://netlib.org/fdlibm/s_scalbn.c) | `9ad1bb374fc2951ec086474c82373b45bccfdecd34d631974dccf8633f40d99e` |
| [fdlibm e_sqrt.c](https://netlib.org/fdlibm/e_sqrt.c) | `2a6e784d1089eb6351df7e59037de4240d11a5c61967611732f81ad96fe869ce` |
| [CORE-MATH pow.wc](https://core-math.gitlabpages.inria.fr/worst.html), full input file | `c897217c786e157bc775dc75395c12de46e91e6f942462d41b776c7ad7d2e195` |
| Blind patched power C | `0d5eddf3a6898229b47cae9ea9cfe54c57398b15299b3ec727ca1bbdea295cc9` |
| Blind patched scaling C | `67296e493ad4b813d31c598851a6fe7f69642aae2d37b8aebee86b48ad68fc70` |
| Independent patched power C, annotated | `58e881317877d340e95381e6ccd4a2182822b159e35207edc26606a8df2d38e0` |
| Independent patched power C, decimal | `b5019afc679262be363c36e13ffe437d4073f02e4a5dea98738f72ced149e64` |
| Independent patched scaling C | `66d19a67a78dc61d6220b42ed306de9bfa6362424b688c2bf05c66a623201f38` |
| Blind lowercase, space-separated, LF-terminated hex triples | `39919f2323d38cf4eded59687fa883362ec3410a579c50b70a4231bf6e0c19e8` |
| Cross-target binary triples | `92076e46a8d7eeacf7a9b2e6137ea5259583843d826e8c022cbcc80ca93eb257` |
| Independent space-separated hex input pairs | `223e6af2652f7d452cbdae37230e2c1416c83b13036dad68c034013938801046` |
| Independent space-separated hex triples, either build | `a4ebb7afbbeeeff84db8228b079196c29c2bcd45b65fc396e7026263589f89c7` |

## MPFR characterization

MPFR 4.2.2 evaluated the 189 rows with positive finite nonzero base and finite
nonzero exponent among the 211 blind triples. The [driver](replay/characterize.c)
sets precision to 53 and exponent bounds to −1073 and 1024, imports input doubles
exactly, then uses `mpfr_pow` and `mpfr_subnormalize` with nearest-even rounding
and the original ternary result. It reported **14 differences, each between
adjacent binary64 encodings**, including repeated input rows. The
[mismatch rows](replay/mpfr-mismatches.txt) list base, exponent, fdlibm result and
correctly rounded MPFR result. These differences characterize the finite
approximation. The conformance oracle is pinned fdlibm.

## Replay

Place the three hash-verified Netlib C inputs in an empty scratch directory.
From this evidence directory, run:

```sh
shasum -a 256 -c replay.sha256
sh replay/run.sh "$scratch"
python3 -m http.server --bind 127.0.0.1 --directory "$scratch" 8127
```

The script generates the native result first, reproduces the before/after P5
comparison and generates the secondary Wasm fixture. It requires
`rustup target add --toolchain 1.91.1 wasm32-wasip1`. Open
`http://127.0.0.1:8127/browser.html` in Chromium and check its one-line receipt.
The [browser replay page](replay/browser.html) supplies the four WASI imports
used by this fixture and reads the Rust probe's stdout.

For MPFR, build [MPFR 4.2.2](https://www.mpfr.org/mpfr-4.2.2/) with GMP and place
its `mpfr.pc` on the pkg-config search path. The release tarball
`mpfr-4.2.2.tar.xz` had SHA-256
`b67ba0383ef7e8a8563734e2e889ef5ec3c3b898a01d00fa0a6869ad81c6ce01`.

```sh
clang -std=c11 -O2 -ffp-contract=off -fno-fast-math \
  replay/characterize.c $(pkg-config --cflags --libs mpfr) -o "$scratch/characterize"
"$scratch/characterize" < replay/vectors.txt > "$scratch/mpfr-mismatches.txt"
cmp replay/mpfr-mismatches.txt "$scratch/mpfr-mismatches.txt"
```

The [replay checksum manifest](replay.sha256) identifies the retained tooling,
inputs and MPFR output rows. Large generated corpora and target binaries are
reproducible from these inputs and are kept out of the source tree.

## Featureless Cargo and graph input stamp

From the PigIron root, both Cargo checks passed with Rust 1.91.1.

```sh
cargo +1.91.1 check --locked --offline --manifest-path gen/number-power/Cargo.toml --lib
cargo +1.91.1 check --locked --offline --manifest-path gen/number-power/Cargo.toml --lib --no-default-features
node .specgraph/workflow/tools/specgraph.ts --root "$PWD" check number-power
```

Cargo's default configuration has no features in this crate.
The graph check passed RUST-UNIT-1 and RUST-UNIT-2 plus all 15 Cargo tests following the square-root comparison regression.
The [scoped graph input stamp](../../../../gen/number-power/check/inputs.sha256)
at qualification was
`adb218b1c8b871232379cf6832593c2326bfdfa7597aed87a2b4ae0a37c4c5fb`.
