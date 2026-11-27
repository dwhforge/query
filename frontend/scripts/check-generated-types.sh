#!/usr/bin/env bash
# ADR-0029: regenerated bindings must match committed tree, including untracked files.
# cwd=backend for cargo so .cargo/config.toml is discovered.
set -euo pipefail
REPO_ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$REPO_ROOT"

GEN_DIR="common/contracts/typescript"
if [[ ! -d "$GEN_DIR" ]]; then
  echo "missing $GEN_DIR" >&2
  exit 1
fi

TMP="$(mktemp -d "${TMPDIR:-/tmp}/dwh-ts-types.XXXXXX")"
cleanup() { rm -rf "$TMP"; }
trap cleanup EXIT

manifest_before="$TMP/before.txt"
(
  cd "$GEN_DIR"
  find . -type f ! -name 'package.json' | sed 's|^\./||' | sort
) >"$manifest_before"

BACKUP="$TMP/backup-generated"
cp -a "$GEN_DIR" "$BACKUP"
find "$GEN_DIR" -type f -name '*.ts' -delete

set +e
(
  cd backend
  # Do not let agent/CI CARGO_TARGET_DIR bypass backend/.cargo target-dir.
  unset CARGO_TARGET_DIR
  export PATH="${CARGO_HOME:+$CARGO_HOME/bin:}$HOME/.cargo/bin:$PATH"
  cargo run -q -p dwh-pipeline --bin export-ts
  ec1=$?
  cargo run -q -p dwh-host --bin export-ts-host
  ec2=$?
  exit $((ec1 != 0 || ec2 != 0 ? 1 : 0))
)
ec=$?
set -e

if [[ $ec -ne 0 ]]; then
  rm -rf "$GEN_DIR"
  mv "$BACKUP" "$GEN_DIR"
  echo "export-ts failed" >&2
  exit 1
fi

if [[ ! -f "$GEN_DIR/package.json" && -f "$BACKUP/package.json" ]]; then
  cp "$BACKUP/package.json" "$GEN_DIR/package.json"
fi

manifest_after="$TMP/after.txt"
(
  cd "$GEN_DIR"
  find . -type f ! -name 'package.json' | sed 's|^\./||' | sort
) >"$manifest_after"

if ! diff -u "$manifest_before" "$manifest_after" >"$TMP/manifest.diff"; then
  echo "Generated type inventory changed:" >&2
  cat "$TMP/manifest.diff" >&2
  rm -rf "$GEN_DIR"
  mv "$BACKUP" "$GEN_DIR"
  exit 1
fi

if ! diff -ruN --exclude=package.json "$BACKUP" "$GEN_DIR" >"$TMP/content.diff"; then
  echo "Generated type contents drifted:" >&2
  cat "$TMP/content.diff" >&2
  rm -rf "$GEN_DIR"
  mv "$BACKUP" "$GEN_DIR"
  exit 1
fi

rm -rf "$GEN_DIR"
mv "$BACKUP" "$GEN_DIR"
echo "OK: generated types fresh ($GEN_DIR)"
