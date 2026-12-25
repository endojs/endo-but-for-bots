# Try/catch expectation gate

`try.txt` records the direct files in `language/statements/try` from the checked-in
Test262 subset (upstream provenance: `../baseline/provenance.json`).
It covers 102 cases: 99 execute and three explicitly skip tail-call optimization.
The list records 190 case/mode outcomes, including the skip reasons.
The `test-ironhorse-oracle` CI job runs this exact slice with the XS oracle enabled.
Failures, lost coverage, unexpected cases, and changed skip reasons fail the gate.
An expected failure becoming a skip also always gates, independently of the
strict-skip-reasons option.

Run from `rust/engine`:

```sh
RUST_MIN_STACK=33554432 \
GARDEN_TEST262_TIP=be13516fb6441b950ba8a3df97eb34062c186972 \
cargo run -p ironhorse-262 --bin endot-ih -- \
  --direct-only --strict-skip-reasons \
  --expectations ironhorse-262/expectations/try.txt language/statements/try
```

To accept reviewed changes, replace `--expectations` with `--update-expectations`
and commit the resulting list diff.

## Complete corpus gates

`ironhorse.txt` records every case and execution mode in the checked-in
`test/ironhorse` subtree.
The oracle CI job checks the entire list, alongside the focused try/catch list.
The source scope in a list header is relative to the Test262 `test/` directory,
so an absolute checkout path does not make a baseline host-specific.

A failure is written as `fail:"diagnostic"`, with a JSON-quoted diagnostic.
Newlines, tabs, quotes, and backslashes round-trip without adding list rows.
Legacy bare `fail` entries mean an empty diagnostic; they are not wildcards.
A known failure with the same diagnostic may remain green under an expectation
list, but a different diagnostic or a transition to skip always fails the gate.
Running without a list still requires zero failures.

`whole-tree/` contains one list per bounded batch of the pinned upstream corpus,
plus `manifest.txt`, the exact complete batch discovery plan.
The nightly workflow runs the whole tree against these lists.
Missing or new batches, missing or extra shards, and per-mode expectation drifts
fail the gate.
The baseline digest participates in resume identity, so editing a list forces its
observations to be checked again.
A quarantined or interrupted worker cannot produce a successful expectation run.

The `test-ironhorse-language-gate` pull-request job gates every batch under
`language/` against these lists, with `full-run.sh --subtree language`.
A subtree run is checked in subset mode: each batch it discovers must be in
`manifest.txt` and have its list, while the batches outside the subtree are left
to the nightly whole-tree run.
A change that flips a `language/` row therefore fails on its pull request,
until its list is regenerated from a complete whole-tree sweep.

Generate replacement whole-tree lists into a new directory, retaining the output
until every batch has completed:

```sh
bash rust/engine/ironhorse-262/scripts/full-run.sh \
  --output /tmp/ironhorse-baseline-run \
  --update-expectations-dir /tmp/ironhorse-baseline-shards
```

The manifest is written only after a complete, non-quarantined sweep.
Review the full generated directory against `whole-tree/` before accepting it.
To compare an existing baseline:

```sh
bash rust/engine/ironhorse-262/scripts/full-run.sh \
  --expectations-dir rust/engine/ironhorse-262/expectations/whole-tree
```

## The spec grade

`endot-ih` also grades each case and mode on Iron Horse's own observation,
beside oracle agreement (`designs/ironhorse-test262-grading-discipline.md`).
The oracle has no vote: a positive case passes when Iron Horse runs it to
a normal return (an async case also signals `$DONE` success), an early
negative when Iron Horse's front end rejects it, and a runtime negative
when Iron Horse throws the expected type, whatever XS did. Only a pass
earns credit: a shared failure, a limit abort and a named gap are all
misses on this axis. The observation lists keep the oracle-relative
outcome.

- `--known-failures FILE` lists exact `case:mode` IDs
  (`language/x.js:strict`), one per line, `#` comments allowed, no
  wildcards and no duplicates. A listed miss is `XFAIL`; a listed pass is
  `XPASS`.
- `--exceptions FILE` is a TSV of case path, kind, exact observation and
  reason, with `\\`, `\t`, `\n` and `\r` escaped. The kinds are
  `EXCEPTION` (an accepted gap), `CONFLICT` (the reason cites the
  contradicting test by path) and `INVALID_TEST` (the reason cites the
  40-hex upstream commit that fixed the test; the row is `EXCLUDED`). A
  row matches only when every mode reproduces its observation exactly, the
  token the observation lists record (`fail:"…"`, `skip:…`); a
  "missing prerequisite" reason matches only an explicit missing-feature
  skip, never a throw.
- `--grade normal|strict`: normal fails on `FAIL` and `XPASS`, strict
  also on `XFAIL`. Both come from the same run, and the report's `grade:`
  section shows both with counts per tree.

A panic (`ironhorse-worker-panic`), an interrupted run (`ironhorse-hang`)
or a quarantined worker is always `FAIL`: neither list can excuse it, the
known-failures writer refuses it, and the exceptions parser rejects it.

### The committed records

- `known-failures.txt` is every spec-grade miss of the whole-tree sweep at
  the pinned test262, written by `full-run.sh --update-known-failures`
  (16,585 rows at `be13516`; 82,984 rows pass). It may only shrink:
  `scripts/known-failures-ratchet.sh --base REF` fails on an ID that REF's
  list lacks, and the nightly runs it against the previous commit. A fix
  makes its rows `XPASS`, which fails the normal grade until they are
  removed.
- `staging/` and `known-failures-staging.txt` are the staging tree's own
  shards, manifest and known-failures list, written by one `full-run.sh
  --staging` sweep at the pin (`be13516`: 76 batches, 1,483 cases; on the
  spec grade 2,314 case modes pass and 460 fail, all 460 listed). Staging is
  scored apart and its grade is informational: it never fails the sweep.
  One case, `sm/generators/iterator-next-non-object.js`, sits at the case
  bound: XS gives up after about 58 s a mode, against 60 s. Iron Horse alone
  stops at its heap ceiling in every mode, and a completed run records that
  as `ironhorse-aborted-limit` whatever XS does, so a run that times out on
  the case records the same row (`oracle_independent_limit_result`,
  `src/xst.rs`) rather than `oracle-nontermination`.
- `exceptions.tsv` is empty. A row lands only in a pull request a named
  maintainer approves; until then an accepted gap stays a known failure.
  `grade-drafts/exceptions.tsv` holds 364 drafts for that review.
- `grade-drafts/hand-sort-causes.tsv` sorts the 100 rows `grade-migrate`
  could not place into causes (engine bug, missing feature, harness,
  expected-by-design), each with its spec verdict and a reason.
