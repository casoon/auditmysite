#!/usr/bin/env bash
# Pre-tag checks that do not wait for the full-QA dispatch (#1360).
#
# Runs, in this order:
#   1. (--dispatch) `gh workflow run ci.yml` on the current branch, so GitHub works
#      on the full QA while the local checks below run
#   2. a release build of the binary
#   3. the reference run (reference_sites_test, live sites against their bands)
#   4. the privacy reference run (scripts/privacy-reference.py live)
#   5. the commands of "Human release smoke" in docs/guides/development.md:
#      two sites in German and English as PDF, a 5-URL batch, both terminal tables
#
# Everything is written to reports/release-smoke/ (gitignored). The script does not
# read the reports: the PDFs, the batch and the tables are read by a person (#924).
# The reference and privacy runs are live and can flake (a page left `Partial`):
# a red result there is repeated once by hand before it counts.
#
# Usage: scripts/release-smoke.sh [--dispatch] [--de-site URL] [--en-site URL] [--urls-file FILE]
set -euo pipefail

REPO_ROOT=$(git rev-parse --show-toplevel)
cd "$REPO_ROOT"

DE_SITE="https://www.casoon.de"
EN_SITE="https://www.gov.uk"
URLS_FILE=""
DISPATCH=0

usage() {
  sed -n '2,18p' "$0" | sed 's/^# \{0,1\}//'
  exit "${1:-0}"
}

while [ $# -gt 0 ]; do
  case "$1" in
    --dispatch) DISPATCH=1 ;;
    --de-site) DE_SITE="${2:?--de-site needs a URL}"; shift ;;
    --en-site) EN_SITE="${2:?--en-site needs a URL}"; shift ;;
    --urls-file) URLS_FILE="${2:?--urls-file needs a file}"; shift ;;
    -h | --help) usage 0 ;;
    *) echo "release-smoke: unknown argument: $1" >&2; usage 2 ;;
  esac
  shift
done

OUT="reports/release-smoke"
mkdir -p "$OUT"
failed=()

# run <name> <command...>: the output goes to $OUT/<name>.log, a failure is recorded
# and the next step still runs, so one red check does not hide another.
run() {
  local name="$1"
  shift
  echo "release-smoke: $name"
  if "$@" >"$OUT/$name.log" 2>&1; then
    echo "  ok ($OUT/$name.log)"
  else
    echo "  FAILED ($OUT/$name.log)"
    failed+=("$name")
  fi
}

if [ "$DISPATCH" = "1" ]; then
  branch=$(git branch --show-current)
  [ -n "$branch" ] || { echo "release-smoke: no branch checked out" >&2; exit 2; }
  git ls-remote --exit-code --heads origin "$branch" >/dev/null ||
    { echo "release-smoke: push $branch first, the dispatch runs the pushed code" >&2; exit 2; }
  echo "release-smoke: dispatching ci.yml on $branch ($(git rev-parse --short "origin/$branch"))"
  gh workflow run ci.yml --ref "$branch"
  echo "  follow it: gh run list --workflow ci.yml --branch $branch --limit 1"
fi

echo "release-smoke: cargo build --release"
cargo build --release --bin auditmysite
TARGET_DIR=$(cargo metadata --format-version 1 --no-deps | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')
BIN="$TARGET_DIR/release/auditmysite"

run reference-sites cargo test --test reference_sites_test -- --ignored --nocapture
run privacy-reference python3 scripts/privacy-reference.py live

if [ -z "$URLS_FILE" ]; then
  URLS_FILE="$OUT/smoke-urls.txt"
  echo "release-smoke: first five sitemap URLs of ${DE_SITE%/} -> $URLS_FILE"
  curl -fsS "${DE_SITE%/}/sitemap.xml" | grep -o '<loc>[^<]*</loc>' | sed 's/<[^>]*>//g' | head -n 5 >"$URLS_FILE" ||
    { echo "release-smoke: no sitemap URLs from ${DE_SITE%/}; pass --urls-file" >&2; exit 2; }
fi

# An audit exits 0 (pass), 1 (warn) or 2 (fail verdict) when it finished; those are
# findings for the reader, not a broken run. Only a missing output file is a failure.
audit() {
  local name="$1" out="$2"
  shift 2
  echo "release-smoke: $name"
  "$BIN" "$@" >"$OUT/$name.log" 2>&1 || true
  if [ -s "$out" ]; then
    echo "  ok ($out)"
  else
    echo "  FAILED: no $out ($OUT/$name.log)"
    failed+=("$name")
  fi
}

audit de-site-de "$OUT/smoke-de-site-de.pdf" "$DE_SITE" --full -f pdf --lang de -o "$OUT/smoke-de-site-de.pdf"
audit de-site-en "$OUT/smoke-de-site-en.pdf" "$DE_SITE" --full -f pdf --lang en -o "$OUT/smoke-de-site-en.pdf"
audit en-site-de "$OUT/smoke-en-site-de.pdf" "$EN_SITE" --full -f pdf --lang de -o "$OUT/smoke-en-site-de.pdf"
audit en-site-en "$OUT/smoke-en-site-en.pdf" "$EN_SITE" --full -f pdf --lang en -o "$OUT/smoke-en-site-en.pdf"
audit batch "$OUT/smoke-batch.pdf" --url-file "$URLS_FILE" --full -f pdf --lang en -o "$OUT/smoke-batch.pdf"
# The tables go to stdout: keep them as text next to the PDFs.
echo "release-smoke: tables"
"$BIN" "$DE_SITE" --lang de >"$OUT/smoke-table-de.txt" 2>&1 || true
"$BIN" "$EN_SITE" >"$OUT/smoke-table-en.txt" 2>&1 || true
for t in smoke-table-de smoke-table-en; do
  [ -s "$OUT/$t.txt" ] || failed+=("$t")
done

echo
echo "release-smoke: done. To read by a person (docs/guides/development.md, Human release smoke):"
{ ls -1 "$OUT"/*.pdf "$OUT"/*.txt 2>/dev/null || true; } | sed "s/^/  /"
echo "  batch: all five URLs audited, none failed or partial: jq '.pages | length' $OUT/smoke-batch.json"
if [ "${#failed[@]}" -gt 0 ]; then
  echo "release-smoke: FAILED: ${failed[*]}"
  exit 1
fi
echo "release-smoke: nothing failed. The dispatch result and the reading of the reports are still open."
