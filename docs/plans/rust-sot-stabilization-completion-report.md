# Rust SoT stabilization — completion report

**Branch:** `feature/moving_to_rust`  
**Base:** `6a9aa9ff6c2e2845ddb2bb69431432aef2483f2d`  
**Fingerprint:** `hcf_e711c57470882bb0`

This increment finishes Rust SoT stabilization before product-level work resumes. Implementation lives on the base HEAD as an uncommitted worktree delta (commit not requested).

## Delivered

1. Fail-closed wire fingerprint (`FingerprintError`; export-ts-host non-zero exit).
2. Parallel-safe embed proof (no mutation of `api_fingerprint.txt`).
3. `ResourceGate` + flock for shared FS mutations; §11 docs updated.
4. `commitMappingProjectEdit` with `once`/`retry`; createCheck/applyMap are once-only.
5. Typed domain errors at Mapping tuple plan + Host reference/Postgres boundaries.
6. Prioritized invariant Partials closed (matrix updated).
7. `query_edit` IPC measured (100/1k/10k); full-Project retained — [query-edit-ipc-perf.md](./query-edit-ipc-perf.md).
8. Full acceptance green on this tree — [rust-sot-stabilization-status.md](./rust-sot-stabilization-status.md).

## Electron E2E

**110 passed / 0 failed / 2 skipped** against freshly built `target/release/dwh-host` + UI (~6.5m).
