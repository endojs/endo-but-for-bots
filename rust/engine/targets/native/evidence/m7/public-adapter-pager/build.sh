#!/usr/bin/env bash
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$1" && pwd)
mkdir "$2"
root=$(cd "$2" && pwd)
pin=62b5e93f6ab4064917e95f8b530b310fa36f4a5e
mkdir "$root/src"
git -C "$repo" archive "$pin" Cargo.toml Cargo.lock rust-toolchain.toml rust | tar -xf - -C "$root/src"
cd "$root/src"
mkdir c
test "$(git -C "$repo" rev-parse "$pin:c/moddable")" = "$(git -C "$repo/c/moddable" rev-parse HEAD)"
test -z "$(git -C "$repo/c/moddable" status --porcelain)"
ln -s "$repo/c/moddable" c/moddable
for name in archive_text_endowments ses_boot worker_bootstrap daemon_bootstrap; do
    cp "$repo/rust/endo/xsnap/src/$name.js" rust/endo/xsnap/src
done
python3 - "$here" <<'PY'
import sys
from pathlib import Path
p = Path("rust/endo/tests/ironhorse_authorized_child_delivery/scale.rs")
s = p.read_text()
anchor = """    sqlite.into_store().close().unwrap();
    let store = SqliteHeapStore::open_allocator_collection_publication(&database, profile).unwrap();"""
assert s.count(anchor) == 1
copy = """    if let Some(output) = std::env::var_os("IH_WINDOW_SAVE") {
        assert!(!database.with_extension("sqlite-wal").exists());
        assert!(!database.with_extension("sqlite-shm").exists());
        std::fs::copy(&database, output).unwrap();
    }
"""
s = s.replace(anchor, anchor.replace('    let store =', copy + '    let store ='))
p.write_text(s + '\n' + (Path(sys.argv[1]) / "bridge.rs").read_text())
PY
export RUST_MIN_STACK=33554432 CARGO_TARGET_DIR="$root/target" CARGO_INCREMENTAL=0
for label in control observed; do
    if [[ "$label" == observed ]]; then
        export IH_PG1_CC="$(command -v cc)" IH_PG1_BUILD="$root"
        export CC="$PWD/rust/engine/targets/native/map/pager/cc.py"
    fi
    cargo +1.91.1 test --offline --locked --release -p endo --features native-delivery,publication-test-hooks \
        --test ironhorse_authorized_child_delivery --no-run --message-format=json-render-diagnostics \
        > "$root/$label.cargo.jsonl" 2> "$root/$label.build.log"
    python3 - "$root" "$label" <<'PY'
import json
from pathlib import Path
import shutil, sys
root, label = Path(sys.argv[1]), sys.argv[2]
items = (json.loads(s) for s in (root / f"{label}.cargo.jsonl").read_text().splitlines())
exe, = (i["executable"] for i in items if i.get("target", {}).get("name") == "ironhorse_authorized_child_delivery" and i.get("executable"))
shutil.copy2(exe, root / label)
PY
done
test -s "$root/sqlite3.observed.c"
