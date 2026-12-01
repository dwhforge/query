#!/usr/bin/env bash
# ADR-0029: regenerated bindings + Host API fingerprint must match committed tree.
# cwd=backend for cargo so .cargo/config.toml is discovered.
# Freshness never silently repairs committed files — restore original tree on drift.
set -euo pipefail
REPO_ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$REPO_ROOT"

GEN_DIR="packages/contracts"
FP_FILE="backend/crates/dwh-host/src/generated/api_fingerprint.txt"
if [[ ! -d "$GEN_DIR" ]]; then
  echo "missing $GEN_DIR" >&2
  exit 1
fi
if [[ ! -f "$FP_FILE" ]]; then
  echo "missing $FP_FILE (run types:generate)" >&2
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
cp -a "$FP_FILE" "$TMP/fp.before"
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

restore() {
  rm -rf "$GEN_DIR"
  mv "$BACKUP" "$GEN_DIR"
  cp -a "$TMP/fp.before" "$FP_FILE"
}

if [[ $ec -ne 0 ]]; then
  restore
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
  restore
  exit 1
fi

if ! diff -ruN --exclude=package.json "$BACKUP" "$GEN_DIR" >"$TMP/content.diff"; then
  echo "Generated type contents drifted:" >&2
  cat "$TMP/content.diff" >&2
  restore
  exit 1
fi

if ! diff -u "$TMP/fp.before" "$FP_FILE" >"$TMP/fp.diff"; then
  echo "Host API fingerprint drifted (api_fingerprint.txt):" >&2
  cat "$TMP/fp.diff" >&2
  restore
  exit 1
fi

# contracts HOST_API_FINGERPRINT must equal embedded Host file
fp_txt="$(tr -d '[:space:]' <"$FP_FILE")"
fp_ts="$(sed -n 's/.*HOST_API_FINGERPRINT = \"\(hcf_[0-9a-f]*\)\".*/\1/p' "$GEN_DIR/commands.ts" | head -1)"
if [[ -z "$fp_ts" || "$fp_txt" != "$fp_ts" ]]; then
  echo "fingerprint mismatch: api_fingerprint.txt='$fp_txt' commands.ts='$fp_ts'" >&2
  restore
  exit 1
fi

restore
echo "OK: generated types + API fingerprint fresh ($GEN_DIR, $FP_FILE)"
