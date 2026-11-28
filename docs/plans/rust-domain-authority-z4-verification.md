# ADR-0056 Z4 verification

**Base (Z3 tip):** `909111481d10c346f2a8575c2239c4d10aa77589`  
**Matching/provenance slice:** `952ef4c9caf5f3359daf39d38d0ec751d075369e`  
**Thin-DTO / root_path IPC follow-up:** recorded after commit (see Gates SHA below)

## Delivered

| Item | Status |
|------|--------|
| X-015 MappingCheck optional attrs | `#[ts(as = "Option<Vec<String>>", optional)]` |
| X-014 identity allocation | Documented RETAIN client mint; no UUID RPC |
| X-021 ObjectTarget | RETAIN pinned `#[ts(type=…)]` matching custom Serde |
| X-022 `root_path` | Disk skip retained; Host IPC reinjects via `project_to_ipc_value` |
| Eliminate thin DTOs | `KeyMapWriteResult` / `KeyMapReadResult` / `MatchingMergeItem` exported from engine; Host Dto wrappers removed (deprecated aliases kept) |
| Matching Fixture provenance | Rust enum + `DemoEvidenceRefused`; no silent→manual |
| Revision semantics | Stale state + evidence_revision mismatch for confirm/alternative |
| Nullable observational evidence | Scoped Host registries in `commitMatchingSession` + regression |
| X-019 reclassification | Domain slices → Phase 1b handoff |
| Phase 1 handoff plan | [rust-domain-authority-phase1-handoff.md](rust-domain-authority-phase1-handoff.md) |
| Typed RPC registry | Remains open infra; no parallel TS registry |

## Gates

| Gate | Result |
|------|--------|
| `export-ts-types.sh` | OK |
| Application/UI/CLI typecheck | OK |
| `cargo test -p dwh-engine --lib matching::` | 43 OK |
| `cargo test -p dwh-host --lib commands::{matching,keymap}` | OK |
| `wire_contract_fixtures` / `wire_contract_shared_fixtures` | 5+5 OK |
| Matching `commitSave` unit tests | OK (`matching commitSave materialize ok`) |

**Tested SHA:** fill after commit of thin-DTO / `root_path` IPC follow-up.

## Non-claims

Phase 1 **not** started. No repo restructure / new runtime layers.
