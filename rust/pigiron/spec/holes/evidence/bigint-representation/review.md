# Native BigInt representation review

The reviewed crate uses the default featureless Rust target and has one direct,
featureless Cargo path dependency on `bigint-arithmetic`.
The graph names the same predecessor in `depends:`.
The [reviewed predecessor lock](dependency-lock.json) byte-matches its graph lock
and every file listed in that lock hashes to the recorded value.
Both scoped check stamps match a fresh `rust-inputs` computation, and the
consumer's canonical manifest and Cargo lockfile match their generated forms.
The [Cargo receipt](native-cargo-receipt.json) lists exact source and input hashes.
Its executables came from an isolated coordinator rebuild and passed each of the
11 tests individually. The receipt identifies those executables by hash, which
can vary across build roots. Specgraph also passed 11/11 in the ported unit.
[Replay the native build](replay-native.py) with the PigIron graph root as its
sole argument.

## Mutation lineage

The eight-test frozen suite and eleven-test ported suite ran the same corrected
52 controls on unchanged library sources and unchanged original checks.
The first frozen run had two invalid edits, S30 and S44. Those edits were
corrected and rerun before freezing the lineage, and both were killed.
The frozen result was 35 killed, 13 check gaps and four equivalents.
Two additive files supply the three new public tests.
The full ported replay killed 45 controls. Its seven survivors are four
equivalents and three genuine architecture gaps in the aarch64 Apple Darwin
64-bit little-endian public suite. Both complete runs had zero invalid,
timed-out or unrun controls. Excluding the equivalents, the frozen score is
35/48 and the ported public score is 45/48. The auxiliary results do not enter
that public score.

The [exact semantic edits](semantic-mutants.json), [full two-run ledger](mutation-lineage.tsv),
[baseline classification reasons](frozen-classifications.json) and
[lineage receipt](lineage-receipt.json) identify the controls and check inputs.
The receipt defines the sole generated comparison mutant.
The independent Specgraph port simulation exercised the ten newly killed controls
with four jobs; the full coordinator replay confirmed all ten at three jobs.
The [wide and scalar checks](adv-wide-and-logical.rs) and
[bounded-work check](adv-wide-bounded-work.rs) match the ported files byte for
byte. S47 through S50 exhausted the independent probe's two-second child CPU
budget and the original passed. The public bounded-work check uses child processes
and a separate wall-clock cleanup deadline. This detects the tested scans.
The source review supplies the general work argument.

## Target width and byte order

The independent audit used Rust/Cargo 1.91.1, Node v22.23.4 and Clippy 0.1.91.
The pristine and S26 harnesses compiled for `wasm32-wasip1`. Node WASI Preview 1
ran the exact frozen test `export_width_uses_logical_u64_and_checks_shape_first`.
The original exited 0 with one passing test and S26 exited 101 with the
expected assertion. The two independently run Wasm artifacts are hashed in
the lineage receipt. The 32-bit execution addresses synthetic scalar widths.
No real slice exceeding native address width was tested.

The pristine library passed `cargo +1.91.1 clippy --offline --locked --lib -- -D clippy::host_endian_bytes`.
The exact S41 and S45 variants exited 101 with diagnostics on
`u32::from_ne_bytes` and `u32::to_ne_bytes`, respectively.
The lint guards these two substitutions. There was no big-endian runtime
execution. The architecture holes remain open in the native public suite.

To replay, have the Rust 1.91.1 toolchain, its `wasm32-wasip1` standard library
and Clippy component installed, plus Node v22.23.4 and Python 3.
Run `python3 replay-portability.py /path/to/pigiron` from this evidence directory.
It builds the frozen `checks` harness with Cargo `--offline --locked --target wasm32-wasip1 --test checks --no-run`,
runs the exact test through the included [WASI runner](run-wasi.mjs), and uses
the same Clippy command in isolated crate copies. The replay checks diagnostic
content as well as exit status.

## Independent code audit

The reviewed library, predecessor and contract hashes match the Cargo receipt.
The independent Rust 1.91.1 audit passed eight original tests and three oracle
tests in both debug and release. Python supplied 100,000 signed values with
independently derived bytes and limbs, 100,000 scalar widths or error verdicts,
and the Rust harness checked 2.4 million windows and 262,144 short payload
shapes. Release timing medians for 100,000 batches of view creation and
empty/one-unit windows were approximately 839, 836 and 836 microseconds for
32 KiB, 256 KiB and 2 MiB magnitudes, respectively.
Run [the Python oracle generator and replay](replay-code-audit.py) with the
PigIron graph root. It writes its generated corpus and Cargo build intermediates
beside the script. Its [Rust harness](adv-python-oracle.rs) is included.

The payload constructor reads the sign and optional first magnitude octet.
The limb constructor uses the predecessor's constant-time view and reads the
top word for sizing. Accessors return the borrowed slices. Import and export
validate the entire logical output window before any write. An empty window
visits no source units. For a visited import index `j < ceil(B/4)`,
`4*j < B`, bounding the byte offset by the original slice. Positive export byte
significance similarly gives a word index below the original limb count.
Scalar width validates shape first and uses checked `u64` arithmetic without a
native index conversion. Explicit byte order and the stack-local word conversion
follow from this source review. The featureless libraries forbid unsafe code,
and source inspection and the optimized symbol inventory found no allocation,
store or VM path. There was no protected-memory read tracing, allocator
interposition or fault injection.

A fresh adjudicator checked the five hole records and four equivalence rulings.
The arithmetic dependency lock bytes, scoped stamps, Cargo inputs and mutation fingerprints
matched the recorded generation. The three architecture-sensitive cases remain distinct
from the native arm64 public result.

A dash in the TSV indicates no killing public test or no separate target observation.
