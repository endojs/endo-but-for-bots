#!/usr/bin/env bash
set -euo pipefail
packet=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$1" && pwd)
crate=$(cd "$(dirname "$2")" && pwd)/$(basename "$2")
mkdir "$3"
out=$(cd "$3" && pwd)
pin=$(git -C "$repo" rev-parse 444842aab52cfccd8f7884643378673d3f2af87e)
mkdir "$out/src"
cd "$out/src"
git -C "$repo" archive "$pin" Cargo.lock Cargo.toml rust-toolchain.toml rust | tar -xf -
mkdir c
test "$(git -C "$repo/c/moddable" rev-parse HEAD)" = "$(git -C "$repo" rev-parse "$pin:c/moddable")"
test -z "$(git -C "$repo/c/moddable" status --porcelain)"
ln -s "$repo/c/moddable" c/moddable
for name in archive_text_endowments ses_boot worker_bootstrap daemon_bootstrap; do
    cp "$repo/rust/endo/xsnap/src/$name.js" rust/endo/xsnap/src
done
export RUST_MIN_STACK=33554432 CARGO_NET_OFFLINE=true CARGO_TARGET_DIR="$out/target" CARGO_INCREMENTAL=0
flags=(--offline --release -p endo --features native-delivery,publication-test-hooks --test ironhorse_authorized_child_delivery)
build() {
    cargo +1.91.1 test "${flags[@]}" "$@" --no-run --message-format=json-render-diagnostics
}
copy_binary() {
    python3 - "$out" "$1" <<'PY'
import json, shutil, sys
from pathlib import Path
out, label = Path(sys.argv[1]), sys.argv[2]
records = (json.loads(s) for s in (out / (label + ".jsonl")).read_text().splitlines())
exe, = [r["executable"] for r in records if r.get("target", {}).get("name") == "ironhorse_authorized_child_delivery" and r.get("executable")]
shutil.copy2(exe, out / label)
PY
}
build --locked > "$out/control.jsonl" 2> "$out/control.build.log"
copy_binary control
echo "1b61e0cb3385e17df7db29c565b40fd0350dfe8a076c7eea83d416e30cfd0581  $crate" | shasum -a 256 -c -
tar -xf "$crate"
python3 "$packet/instrument.py" "$out/src"
build > "$out/observed.jsonl" 2> "$out/observed.build.log"
copy_binary observed
for arm in control observed repeat; do
    binary=$arm
    if [[ "$arm" = repeat ]]; then binary=observed; fi
    for shape in fulfill reject; do
        case_prefix=scale::public_authorized_child_group
        if [[ "$shape" = reject ]]; then case_prefix=scale::rejection::public_authorized_child_rejected_await; fi
        for size in 1024 million; do
            extra=()
            if [[ "$size" = million ]]; then extra+=(--ignored); fi
            "$out/$binary" --exact "${case_prefix}_preserves_${size}_live_values" \
                --nocapture "${extra[@]}" > "$out/$arm-$shape-$size.log" 2>&1
        done
    done
done
python3 "$packet/trace.py" "$out/src"
cargo +1.91.1 test "${flags[@]}" --locked -- --ignored --exact \
    scale::public_authorized_child_group_preserves_million_live_values --nocapture > "$out/trace.log" 2>&1
python3 -B "$packet/check.py" "$out" > "$out/measurements.tsv"
