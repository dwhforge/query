#!/usr/bin/env bash
# Regenerate TypeScript bindings from Rust (ADR-0029).
set -euo pipefail
REPO_ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$REPO_ROOT"
cargo run -q --manifest-path backend/Cargo.toml -p dwh-pipeline --bin export-ts
cargo run -q --manifest-path backend/Cargo.toml -p dwh-host --bin export-ts-host
echo "OK: common/contracts/typescript/"
