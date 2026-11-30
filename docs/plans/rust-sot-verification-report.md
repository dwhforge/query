# Rust SoT — Verification Report

**Date:** 2026-11-30  
**Branch:** `feature/moving_to_rust` (dirty working tree; base `26cf563`)  
**Toolchain:** rustc/cargo 1.98.0 via `~/.rustup/toolchains/1.98.0-x86_64-unknown-linux-gnu/bin`  
**Rule:** status is only **Passed** when the command was executed successfully in this session.

| Status | Meaning |
|--------|---------|
| **Passed** | Ran here; exit 0 / all assertions green |
| **Failed** | Ran here; non-zero or assertion failure |
| **Not executed** | Not run in this session |
| **Environment-blocked** | Attempted / known hang or missing capability |

---

## Commands and results

| Area | Command | Result | Notes |
|------|---------|--------|-------|
| Compile | `cargo check -p dwh-pipeline -p dwh-engine -p dwh-host` | **Passed** | Warnings only (ts-rs serde attrs, dead_code) |
| Pipeline query_edit | `cargo test -p dwh-pipeline --lib query_edit` | **Passed** | 16 tests |
| Pipeline graph_authoring | `cargo test -p dwh-pipeline --lib graph_authoring` | **Passed** | 8 tests |
| Pipeline mapping_* | `cargo test -p dwh-pipeline --lib mapping_` | **Passed** | 28 tests (apply/create/check) |
| Engine tuple mapping | `cargo test -p dwh-engine --lib mapping_tuple` | **Passed** | 7 tests |
| Host lib | `cargo test -p dwh-host --lib -- --test-threads=1` | **Passed** | 71 tests |
| Host transport | `cargo test -p dwh-host --test transport -- --test-threads=1` | **Passed** | 6 tests (Tokio wire) |
| Host perf | `cargo test -p dwh-host --release --test perf_sot -- --ignored …` | **Passed** | 1 measurement harness; see [perf report](rust-sot-performance-report.md) |
| Contracts freshness | `bash frontend/scripts/check-generated-types.sh` | **Passed** | Regenerated then clean |
| Application typecheck | `npm run typecheck -w @dwhforge/application` | **Passed** | |
| UI typecheck | `npm run typecheck -w @dwhforge/ui` | **Passed** | |
| CLI typecheck | `npm run typecheck -w @dwhforge/cli` | **Passed** | |
| Architecture | `npm run test:architecture` | **Passed** | 6 manifests + import scan |
| Unit tests (UI+Application) | Custom runner excluding `packages/node-adapter` | **Passed** | 58 files |
| Unit tests (node-adapter hostProcess) | `npm run test:unit` (includes adapter) | **Environment-blocked** | Hangs on fake-host TCP in this environment |
| CLI contract | `npm run cli:build && node --test frontend/tests/dwhq-cli.spec.mjs` | **Passed** | After rebuild for fingerprint sync |
| Electron e2e | — | **Not executed** | |
| Desktop packaged portable launch | — | **Not executed** | Prior Phase 0 blocker |
| Full `cargo test -p dwh-host` (all integration) | — | **Not executed** | `matching_advanced_join` known flaky/stale fixture historically; transport+lib covered |

---

## Product acceptance leftovers

- Uncommitted working tree (~180 paths including generated contracts).
- Residual X-024/X-025 and Matching F-04…F-07 (non-authorizing) — see [migration report](rust-sot-migration-report.md) and [matching audit](rust-domain-authority-matching-final-audit.md).
- Desktop handshake now runs on first bridge RPC; full Electron e2e not re-run here.

---

## Exception register pointer

Authoritative exception list: [zero-manual-domain-mapping-exceptions.md](zero-manual-domain-mapping-exceptions.md)  
Matching residuals: [rust-domain-authority-matching-final-audit.md](rust-domain-authority-matching-final-audit.md) (F-04…F-09).
