---
id: new-target-test262
kind: registry
target: rust
depends: [new-target, script-new-target, test262, base-classes-test262]
affects: [NEWTARGET-QUAL-1, TEST262-SELECT-1, TEST262-RUN-1]
---

# Profile 33 native Test262 qualification

The frozen profile 33 source is revision `e89be9dffbfd2f9012aee7f6d304cd5e197c5db2`.
The retained class32 source is revision `1e47a108579f8adee82a94948711145815cc3f3a`.
Both native release adapters ran with the same runner, selector and original
Test262 harness on the pinned corpus.

| Input | Pin |
| --- | --- |
| Corpus revision | `380d42b73e4b386bdd4364655ca130b03c3ba735` |
| Corpus tree SHA-256 | `2980dcf70d0e290e6a2cc4ad081bd51f2956396a2c22d99099e65cad3e2efec0` |
| Sorted shard IDs SHA-256 | `98d2a98ecca4c6e973f8b6977636d83c9cfa67c0d9aa5c962292bb879bfc6cba` |

The comparison derives the 19 strict IDs by intersecting the four upstream path
patterns in the [Script registry](script-new-target.md) with the selected inventory.
They match the selector's `new-target-development` list, including phase and includes
in the corresponding full report.
Each official shard result matches its full inventory row.

## Native Rust and SQLite acceptance

The all-features Rust suite at `3ac91cb114f784eaa75c54398235041542c80b08` passed
737 tests with 19 ignored.
In a fresh process, a bound Map lookup returned the saved value object and its marker
at both 1,024 and 1,000,000 object keys.
Each wake read one Map entry, used 68 guest credits, and made 134 logical reads
totalling 7,143 bytes.
Opening SQLite through releasing the committed output returned 116 records totalling
7,356 bytes, with 3,838 SQLite VM steps and zero full-scan steps.

## Checkpoint portability

After native acceptance, Chrome 158.0.8127.37 and the native host exchanged the saved
profile 33 state in both directions.
Settlement exhausted 133 credits and succeeded with 134.
Both transfers matched the native SQLite retry and its ordered output.
Verification used 122 credits and matched the native uninterrupted control.
The retained-consumer reply used 736 credits and published byte 59.
Both directions matched the native retained-consumer state and fuel record exactly.

| Checkpoint fixture artifact | SHA-256 |
| --- | --- |
| Native host | `a811431d38ab76310ab46d1631ea697d6108e10512ad8583d6726a9ffa73b9fc` |
| Wasm host | `469073180cdc373c8e3bb4632d0992f8330d5c54c05d116975bbca57f67fd446` |
| Native control report | `3f3c344b1b38f137e6a632004a1fea571dbbac169879699e5520ab1c87de4e9b` |

## Official native results

| Scope | Profile | Attempted | Passed | Harness error | Unimplemented | Failed | Timed out |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Shard | 32 | 19 | 0 | 0 | 19 | 0 | 0 |
| Shard | 33 | 19 | 4 | 12 | 3 | 0 | 0 |
| Full | 32 | 38,163 | 945 | 23,369 | 13,849 | 0 | 0 |
| Full | 33 | 38,163 | 959 | 23,410 | 13,794 | 0 | 0 |

The profile 32 run matches the retained class32 report row for row.
Running the profile 33 binary explicitly as profile 32 reproduces all 103,719
historical rows, including adapter replies, 64,942 exclusions and 614
unclassified records.
The selected IDs and recorded phases and includes are identical across profiles.

All 55 changes start from `unimplemented`.
The four focused passes cover the two Script contexts and the two escaped tokens.
The ten outside-shard passes cover invalid assignment and prefix/postfix update
targets, including parenthesized forms.
All 14 certify parse `SyntaxError` before harness evaluation.
A separate Node parse check rejects the same 14 sources.

The other 41 changed bodies compile in profile 33 and stop in the original
`sta.js` with a runtime `TypeError` after one completed harness script.
This includes 29 outside-shard bodies spanning bound construction, async functions
and arrows, methods, deletion of non-reference values and staging fixtures.
The three unchanged focused bodies involve derived construction or superclass access.
The full inventory remains under exclusion-ledger review.

## Own-method diagnostic and direct controls

| Profile | Attempted | Passed | Failed | Unimplemented |
| ---: | ---: | ---: | ---: | ---: |
| 32 | 19 | 0 | 0 | 19 |
| 33 | 19 | 14 | 2 | 3 |

The diagnostic defines an own `Test262Error.prototype.toString` property in
`sta.js`.
It records four parse-negative passes and ten runtime completions, including
the async unary-expression fixture with its actual `asyncHelpers.js` include.
The two runtime `TypeError` replies follow evaluation of both harness scripts.
Independent no-harness controls verify that both profiles lack `Reflect.apply`
and `Reflect.construct`, as well as `Proxy`, `Array.prototype.flatMap` and
the global `Function` used by other fixtures.
The three heritage-dependent bodies still report unimplemented in direct parse probes.

The [case ledger](new-target-test262.tsv) records all 19 focused IDs and every
changed outside-shard ID.
Separate columns preserve official outcomes and replies, focused diagnostic
outcomes and replies, direct parse controls for both profiles and the profile 33
own-method reply for each listed case.
The 29 outside-shard bodies reaching the original `sta.js` have 23 normal
completions, five runtime throws and one include failure after the diagnostic
substitution.
The throws include three Reflect.construct-dependent bind cases, the staging
Proxy case and the poisoned species case.
The include failure occurs in `propertyHelper.js`, which references the
unavailable global `Function`.
No-harness controls also verify constructor identity in class and object computed
keys and parameter initializers, including capture by an arrow and reset on a call.

## Replay from clean checkouts

Set `source33` and `source32` to clean checkouts of the revisions above, `corpus`
to the pinned Test262 tree, and `out` to a report directory.
Use absolute paths.
Install the JavaScript dependencies in the profile 33 checkout for the pinned runner.
Build each profile from its own checkout and run both with the profile 33 runner.

```sh
mkdir -p "$out"
(cd "$source33" && corepack yarn install --immutable) || exit 1
for src in "$source32" "$source33"; do
  (cd "$src" && cargo build --release -p pigiron --bin pigiron-test262 \
    --features conformance-cli --locked --target-dir "$src/target") || exit 1
done

runner="$source33/rust/pigiron/conformance/test262.mjs"
report() {
  name=$1 engine=$2 profile=$3
  shift 3
  status=0
  node "$runner" --target native --corpus "$corpus" --engine "$engine" \
    --script-profile "$profile" --report "$out/$name.json" "$@" || status=$?
  test "$status" -eq 1 && test -s "$out/$name.json"
}
for profile in 32 33; do
  src="$source32"
  if [ "$profile" = 33 ]; then src="$source33"; fi
  engine="$src/target/release/pigiron-test262"
  report "full-$profile" "$engine" "$profile" || exit 1
  report "shard-$profile" "$engine" "$profile" --shard new-target-development || exit 1
  report "diagnostic-$profile" "$engine" "$profile" --shard new-target-development \
    --diagnose-own-method || exit 1
done
report retained-32 "$source33/target/release/pigiron-test262" 32 || exit 1
```

Compare the case arrays independently of machine-specific adapter paths and build hashes.
The diagnostic has its own case array and execution totals.

```sh
python3 - "$out" <<'PYTHON'
import json
import pathlib
import sys

out = pathlib.Path(sys.argv[1])
def read(name):
    return json.loads((out / (name + '.json')).read_text())

def key(row):
    return row['path'], row['variant']

def metadata(row):
    return {k: v for k, v in row.items() if k not in ('outcome', 'reply', 'detail')}

old, new = (read('full-' + p)['cases'] for p in ('32', '33'))
assert len(old) == len(new) == 103719
assert old == read('retained-32')['cases']
assert list(map(metadata, old)) == list(map(metadata, new))
assert [r for r in old if r['outcome'] in ('excluded', 'unclassified')] == [
    r for r in new if r['outcome'] in ('excluded', 'unclassified')]
assert sum(a != b for a, b in zip(old, new)) == 55
for profile, full in ((32, old), (33, new)):
    shard = read(f'shard-{profile}')
    diagnostic = read(f'diagnostic-{profile}')
    focused = {key(r) for r in diagnostic['diagnosticCases']}
    assert len(focused) == 19
    assert [r for r in full if key(r) in focused] == [
        r for r in shard['cases'] if key(r) in focused]
    for report in (read(f'full-{profile}'), shard, diagnostic):
        print(profile, report['shard'], report.get('diagnostic', 'official'),
              report['executionScope']['outcomes'])
PYTHON
```

## Archived report hashes

The frozen source, exact release adapter, build log, raw reports and comparison
programs are in `/private/tmp/pigiron-newtarget33-final.8ipu1n29`.
The predecessor adapter is in `/private/tmp/pigiron-class32-final.l4_3s543`.
The historical full report and selection inventory are in
`/private/tmp/pigiron-classes32-native-final.ycBZleD5`.
Use the preserved binary paths to reproduce the raw report hashes because reports
embed their adapter path.
The replay uses Node v22.23.4 on Darwin arm64.
All seven reports exit with code 1.

```sh
run=/private/tmp/pigiron-newtarget33-final.8ipu1n29
replay=$(mktemp -d)
bash "$run/test262-replay.sh" "$replay"
python3 "$run/test262-compare.py" "$replay" "$replay/new-target-test262.tsv"
python3 "$run/test262-capabilities.py" "$replay"
(cd "$replay" && shasum -c "$run/test262-sha256.txt")
```

The archived adapter uses the release build command above with `--offline`.
The combined selector digest hashes the runner and selector profile bytes in that order.

| Artifact | SHA-256 |
| --- | --- |
| Combined selector | `bd8b77709cbbed0d24107075c2ed2480ac6831ff49070cb2db9d043bb762af63` |
| Profile 32 adapter | `36f9bf75a5a4ec2ab2a1d936d2f10812b43feaee018349da084be835367ccfe9` |
| Profile 33 adapter | `5e04bf14bf3cd0ac073f5b3e9639f00fcaa46035c3f4364447d701e95be9d9aa` |
| Class32 full report | `cbfae72286e971adce23e9004d1936827af207324c80a9e8ec9a250130e1bca3` |
| Class32 selection inventory | `c25bc5acb3db7eda423162522d420a1c8a2fecb746c55d745b5e0d1f9d47a1ba` |
| `full-32.json` | `1b1a46a9402f7c8340d29127e543fe6f2a078fd86d47cbfd699814a920ecd86d` |
| `full-33.json` | `51573587769ec9adf99f9166ae59a13e3ca3468f4450307a0cac7476862c1294` |
| `retained-32.json` | `85b98411e2fe45364071e23a06cee7320736fdb4016ef5ce9c05d9f908181106` |
| `shard-32.json` | `44d48887c8fb2434b53792eefb5a2ed6cd82c9538766efb88f483294ce381dc0` |
| `shard-33.json` | `223dcfc864e71b028f4b2c0fced1a4d6d5011e04a0dbcbb5a475678290d27782` |
| `diagnostic-32.json` | `46c793db91b265e628676589de3d330b0dda64b91a5091687ad670d560324c0c` |
| `diagnostic-33.json` | `2f5cd36507281788b54ab7d79f5bca331f434fbb0727a513cbb905f1a9424268` |
| `new-target-test262.tsv` | `ba7f1dc118743e4672bbbdd095fa768ddae75a4ec3fb2d75c77a28e0e2b749b4` |
| `capability-controls.json` | `8a1cdcfc64173f910b24e64154480d43515659044d4ab92ca63bc8bb1a52a836` |
