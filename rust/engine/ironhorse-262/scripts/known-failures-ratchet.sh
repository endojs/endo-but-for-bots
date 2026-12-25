#!/usr/bin/env bash
# known-failures-ratchet.sh — the shrink-only rule on the spec grade's records
# (designs/ironhorse-test262-grading-discipline.md, § Three records).
#
# Usage: known-failures-ratchet.sh [--base REF]
#
# Checks expectations/known-failures.txt: one exact case:mode ID per line, no
# wildcard, sorted and unique. With --base REF (the commit the change is
# measured against: a pull request's base, or the nightly's previous commit),
# it fails when the list holds an ID that REF's list does not: the list may
# only shrink. A fix that turns a known failure into a pass is caught by the
# sweep itself, whose normal grade fails on the XPASS until the ID is removed.
# Rows added to expectations/exceptions.tsv are listed for the human review
# that every exception needs; they do not fail the check.
set -euo pipefail

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
crate_directory=$(cd "$here/.." && pwd)
list="$crate_directory/expectations/known-failures.txt"
exceptions="$crate_directory/expectations/exceptions.tsv"
base=""
while [ $# -gt 0 ]; do
  case "$1" in
    --base) base="${2:?--base needs a ref}"; shift 2 ;;
    -h|--help) sed -n '2,/^set -euo pipefail$/{ /^set -euo pipefail$/d; p; }' "${BASH_SOURCE[0]}"; exit 0 ;;
    *) echo "known-failures-ratchet: unknown argument: $1" >&2; exit 2 ;;
  esac
done

scratch=$(mktemp -d "${TMPDIR:-/tmp}/known-failures-ratchet.XXXXXX")
trap 'rm -rf "$scratch"' EXIT

ids() { grep -v -e '^#' -e '^[[:space:]]*$' "$1" || true; }

ids "$list" > "$scratch/current"
if grep -v -E '^[^*?[:space:]]+:(sloppy|strict)$' "$scratch/current" > "$scratch/malformed"; then
  echo "known-failures-ratchet: malformed ID(s) in $list:" >&2
  sed 's/^/  /' "$scratch/malformed" >&2
  exit 1
fi
if ! LC_ALL=C sort -u -c "$scratch/current" 2>/dev/null; then
  echo "known-failures-ratchet: $list must be sorted (LC_ALL=C) and unique" >&2
  exit 1
fi
count=$(wc -l < "$scratch/current" | tr -d ' ')
echo "known-failures-ratchet: $count known failure(s)"

[ -n "$base" ] || exit 0
repo_root=$(cd "$crate_directory" && git rev-parse --show-toplevel)
relative=${list#"$repo_root"/}
relative_exceptions=${exceptions#"$repo_root"/}
if ! git -C "$repo_root" cat-file -e "$base:$relative" 2>/dev/null; then
  echo "known-failures-ratchet: $base has no $relative; this change introduces the list"
  exit 0
fi
git -C "$repo_root" show "$base:$relative" | grep -v -e '^#' -e '^[[:space:]]*$' | LC_ALL=C sort -u > "$scratch/base" || true
LC_ALL=C comm -13 "$scratch/base" "$scratch/current" > "$scratch/added"
removed=$(LC_ALL=C comm -23 "$scratch/base" "$scratch/current" | wc -l | tr -d ' ')
echo "known-failures-ratchet: $removed removed since $base"
if git -C "$repo_root" cat-file -e "$base:$relative_exceptions" 2>/dev/null; then
  git -C "$repo_root" show "$base:$relative_exceptions" | grep -v '^#' | LC_ALL=C sort > "$scratch/base-exceptions" || true
  grep -v '^#' "$exceptions" | LC_ALL=C sort > "$scratch/current-exceptions" || true
  if LC_ALL=C comm -13 "$scratch/base-exceptions" "$scratch/current-exceptions" | grep -q .; then
    echo "known-failures-ratchet: exception row(s) added since $base, for a maintainer's review:"
    LC_ALL=C comm -13 "$scratch/base-exceptions" "$scratch/current-exceptions" | cut -f1,2 | sed 's/^/  /'
  fi
fi
if [ -s "$scratch/added" ]; then
  echo "known-failures-ratchet: the list only shrinks; $(wc -l < "$scratch/added" | tr -d ' ') ID(s) added since $base:" >&2
  sed 's/^/  /' "$scratch/added" >&2
  exit 1
fi
