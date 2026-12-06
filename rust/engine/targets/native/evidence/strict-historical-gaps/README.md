# Native recheck of 317 historical strict Test262 differences

The December comparison identified 317 strict variants where PigIron passed and IronHorse
did not when both used the own-method harness under lockdown.
Joining the [baseline verdicts](../verdicts.tsv.gz) by case and mode shows that the
upstream base gained 35 of those passes and retained 282 differences.
One previously matching case began to differ, bringing the upstream total to 283.

At engine revision `9db90e0a3`, the native release runner executed the original
317 subjects with the XS oracle. It installed the unmodified Test262 helpers before
lockdown. The table counts the strict-mode entries from its per-mode expectation report.
The corpus is `380d42b73e4b386bdd4364655ca130b03c3ba735`.

| Native run | Pass | Fail | Skip |
| --- | ---: | ---: | ---: |
| Locked | 35 | 174 | 108 |
| Unlocked | 37 | 174 | 106 |

The 35 locked passes were the same 35 cases that gained a pass at the upstream base.
Among the 108 locked skips, IronHorse and its oracle both failed the positive subject
in 92 cases and both encountered a Test262 failure in another eight.
The runner classified four negative cases as unexpected on the oracle, three cases
as refused, and one as an async skip.
Unlocking gained two passes, one RegExp case and one frozen Array case.
The 174 locked failures include 43 RegExp and 29 AsyncFromSyncIteratorPrototype cases.
The [per-case ledger](comparison.tsv.gz) retains the full reasons in all four columns.

Build the runner in a checkout of `9db90e0a3` with Moddable at `23b4d6b0`, then use
this evidence directory to run the comparison against that binary.
The [script](run.py) checks the subjects and harness digests, executes batches of 20,
and requires exactly one strict result per selected path for each run.
This measures the native conformance runner. Production delivery, store restart and
the full hardened language profile have separate qualification requirements.

```sh
CARGO_INCREMENTAL=0 cargo +1.91.1 build --offline --locked --release \
  --manifest-path "$pinned_checkout/rust/engine/Cargo.toml" -p ironhorse-262 \
  --features ironhorse-vm/consensus --bin endot-ih
python3 -B rust/engine/targets/native/evidence/strict-historical-gaps/run.py \
  /path/to/test262 "$pinned_checkout/rust/engine/target/release/endot-ih" /tmp/strict-gaps.tsv
gzip -dc rust/engine/targets/native/evidence/strict-historical-gaps/comparison.tsv.gz \
  | diff - /tmp/strict-gaps.tsv
```
