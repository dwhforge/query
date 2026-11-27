#!/usr/bin/env bash
# Regenerate TypeScript bindings from Rust (ADR-0029).
# cwd=backend so backend/.cargo/config.toml is loaded (ADR-0054).
set -euo pipefail
REPO_ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$REPO_ROOT/backend"
unset CARGO_TARGET_DIR
export PATH="${CARGO_HOME:+$CARGO_HOME/bin:}$HOME/.cargo/bin:$PATH"
cargo run -q -p dwh-pipeline --bin export-ts
cargo run -q -p dwh-host --bin export-ts-host
echo "OK: common/contracts/typescript/"
