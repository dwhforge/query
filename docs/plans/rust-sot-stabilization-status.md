# Rust SoT stabilization — status

**Branch:** `feature/moving_to_rust`  
**Base HEAD (fetched):** `6a9aa9ff6c2e2845ddb2bb69431432aef2483f2d`  
**Worktree:** uncommitted stabilization delta on that HEAD  
**API fingerprint:** `hcf_e711c57470882bb0` (embed + `HOST_API_FINGERPRINT` + live `host_api_info`)

**Reports:** [rust-sot-final-hardening-report.md](./rust-sot-final-hardening-report.md), [query-edit-ipc-perf.md](./query-edit-ipc-perf.md), [rust-sot-invariant-coverage-matrix.md](./rust-sot-invariant-coverage-matrix.md), [host-concurrency-model-tokio.md](./host-concurrency-model-tokio.md) §11

## Done

- Fingerprint fail-closed + parallel-safe embed test
- Single `REGISTRY` + `DbAffinity` (prior)
- `ResourceGate` for shared filesystem mutations (+ Unix flock)
- Mapping commit retry policy (`once` vs `retry`)
- Typed `DomainError` at Mapping tuple / references / Postgres Host boundaries
- Prioritized invariant Partials closed
- `query_edit` IPC measured; full-Project retained with documented reason
- Full acceptance on this tree (below)

## Acceptance (this tree)

| Check | Command | Result |
|---|---|---|
| cargo check | `(cd backend && cargo check -p dwh-host)` | OK |
| Rust pipeline unit | `cargo test -p dwh-pipeline --lib` | **248** passed |
| Rust engine unit | `cargo test -p dwh-engine --lib` | **216** passed, 1 ignored |
| Rust host unit | `cargo test -p dwh-host --lib` | **102** passed |
| Host transport | `cargo test -p dwh-host --test transport` | **10** passed |
| perf_sot | release `--ignored` sizes 100/1000/10000 | OK (see perf doc) |
| Contracts | `bash frontend/scripts/check-generated-types.sh` | OK / `hcf_e711c57470882bb0` |
| Typecheck | `npm run typecheck` | OK (application/ui/desktop/node-adapter/cli) |
| Architecture | `npm run test:architecture` | OK |
| Application/unit | `npm run test:unit` | **59** files OK |
| Node adapter | `hostProcess.test.ts` (via unit) | OK |
| CLI | `npm run cli:test` | **1** passed |
| Dist independence | `npm run test:dist-independence` | OK |
| Host fingerprint | live `host_api_info` | `apiFingerprint=hcf_e711c57470882bb0` |
| Electron E2E | `npm run test:e2e:electron` | **110** passed, **0** failed, **2** skipped (~6.5m) |

**Environment:** Linux 6.8, Rust 1.98, Node 20.20.2, release `target/release/dwh-host`.

## Deferred

- Compact `query_edit` DTO (measured; ADR required — [query-edit-ipc-perf.md](./query-edit-ipc-perf.md)).
- Commit (not requested).
