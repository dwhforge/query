# Rust SoT stabilization — completion report

**Branch:** `feature/moving_to_rust` (uncommitted work atop `2af4b6f`)  
**API fingerprint:** `hcf_99880cd36530e261`

## Deliverables checklist

| # | Item | Status |
|---|------|--------|
| 1 | Final commit SHA | **Not committed** (per repo policy — ask to commit) |
| 2 | Changed modules | See below |
| 3 | Typed RPC architecture | `register_cmd!` + `TsWire` + sole `REGISTRY` dispatch |
| 4 | Catalog/handler divergence impossible | Compile-time Req/Res bind; 93/93 registered |
| 5 | DTO change alters fingerprint | Yes (bodies hashed); regen updates `api_fingerprint.txt` + `HOST_API_FINGERPRINT` |
| 6 | Untyped RPC count | **0** (`UNTYPED_HOST_COMMAND_TYPES` empty); intentional dynamic SQL payloads remain `JsonValue` only where appropriate |
| 7 | Tokio concurrency | Mutation queue bound + Conflict; existing scheduler tests green |
| 8 | Perf | Sources sync near-linear; compact `query_edit` **deferred** (needs ADR) |
| 9 | Invariant coverage matrix | Updated; high-priority Missing filled |
| 10 | Test execution | See gates |
| 11 | Exception register | X-025 **CLOSED** |
| 12 | Remaining blockers | Electron E2E **76 passed / 35 failed**; see below |

## Architecture

- **Rust:** `command_registry.rs` is authoritative for metadata + handlers. `HostState::dispatch` has no legacy string match.
- **Wire:** ts-rs DTOs → `packages/contracts`; fingerprint = protocol + command meta + DTO TS bodies.
- **TS:** TypedInvoker only; `createDynamicInvoker` removed; Host failures carry `errorDetail.kind`.

## Gates executed

| Gate | Result |
|------|--------|
| `npm run typecheck` | Pass |
| `npm run test:architecture` | Pass |
| `npm run types:check` | Pass |
| `npm run test:unit` (59) | Pass (incl. `hostProcess`) |
| `npm run cli:test` | Pass |
| `cargo test -p dwh-pipeline` (new invariants) | Pass |
| `cargo test -p dwh-host --test matching_advanced_join` | Pass |
| Packaged Desktop host `host_api_info` | Fingerprint **matches** contracts |
| Electron E2E (workers=1, fresh host+UI) | **76 passed, 35 failed, 2 skipped** |

## E2E residual (must not claim green)

Clusters: Matching Basic batch / Suggest Right / Advanced LIVE / Matching Save / some Help Lab switch / a few execution-states / query-editing / workspace-tabs.  
Root cause for earlier total-red run: stale `target/release` fingerprint vs contracts; pack rebuild without `DWH_E2E=1` mid-suite. After rebuild, majority pass; remaining failures need per-spec triage (not claimed fixed here).

## Key code changes

- `backend/crates/dwh-host`: typed registry, handlers, wire_dto, fingerprint, HeavyScheduler bound, matching shortlist Automatic fix
- `backend/crates/dwh-pipeline`: Sources sync linearization; query_edit + mapping_apply invariant tests
- `packages/{contracts,application,ui}`: typed RPC, X-025, bridge migration
- Docs: status, coverage matrix, this report

## Explicit deferrals

1. Compact `query_edit` request/response DTO — contract/ADR change; sync O(n²) fixed.
2. Promote remaining `From<String>` → precise `Validation` (currently typed Internal/Conflict/Cancelled heuristics).
3. Remaining thin matrix Partials (tuple trim n=1..6, empty Append non-consequence).
