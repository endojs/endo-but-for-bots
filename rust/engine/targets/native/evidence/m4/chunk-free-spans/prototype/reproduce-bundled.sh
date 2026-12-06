#!/usr/bin/env bash
# macOS/Homebrew: run the same Python workload through Endo's bundled archive.
set -euo pipefail

archive=${1:?usage: reproduce-bundled.sh /path/to/libsqlite3.a /path/to/observations.tsv [python]}
trace=${2:?provide a path for the TSV observations}
python=$(command -v "${3:-python3}")
archive=$(cd "$(dirname "$archive")" && pwd -P)/$(basename "$archive")
evidence=$(cd "$(dirname "$0")" && pwd -P)
scratch=$(mktemp -d "${TMPDIR:-/tmp}/ih-bundled-sqlite.XXXXXX")
trap 'rm -rf -- "$scratch"' EXIT

module=$("$python" -c 'import _sqlite3; print(_sqlite3.__file__)')
link=$(otool -L "$module" | awk '$1 ~ /\/libsqlite3\.dylib$/ { print $1 }')
test -n "$link"
clang -dynamiclib "-Wl,-force_load,$archive" -install_name "$link" \
  -compatibility_version 9.0.0 -current_version 9.6.0 -o "$scratch/libsqlite3.dylib"

# Independently read the archive's version, source ID and compile options
# through a C executable with the archive linked directly.
cat > "$scratch/native.c" <<'C'
#include <stdio.h>

extern const char *sqlite3_libversion(void);
extern const char *sqlite3_sourceid(void);
extern const char *sqlite3_compileoption_get(int);

int main(void) {
    puts(sqlite3_libversion());
    puts(sqlite3_sourceid());
    for (int i = 0; ; i++) {
        const char *option = sqlite3_compileoption_get(i);
        if (option == NULL) {
            return 0;
        }
        puts(option);
    }
}
C
clang "$scratch/native.c" "$archive" -o "$scratch/native"
"$scratch/native" > "$scratch/metadata.txt"
DYLD_LIBRARY_PATH="$scratch" "$python" -B - "$scratch/metadata.txt" "$evidence/probe.py" > "$trace" <<'PY'
from pathlib import Path
from contextlib import closing
import runpy
import sqlite3
import sys

expected = Path(sys.argv[1]).read_text().splitlines()
version = "3.45.0"
source = "2024-01-15 17:01:13 1066602b2b1976fe58b5150777cced894af17c803e068f5918390d6915b46e1d"
assert expected[:2] == [version, source]
with closing(sqlite3.connect(":memory:")) as connection:
    observed = [
        sqlite3.sqlite_version,
        connection.execute("SELECT sqlite_source_id()").fetchone()[0],
        *(row[0] for row in connection.execute("PRAGMA compile_options")),
    ]
assert observed == expected, (observed, expected)
assert {"ENABLE_API_ARMOR", "DEFAULT_PAGE_SIZE=4096", "ENABLE_STAT4", "THREADSAFE=1"} <= set(observed)
probe = sys.argv[2]
sys.argv[:] = [probe]
runpy.run_path(probe, run_name="__main__")
PY
cp "$scratch/metadata.txt" "$trace.sqlite-build"
