# ADR-0056 Z3 verification

**Base reviewed:** `d5159745ef41a449a85e7f050a371e4955ba10a0`  
**Implementation tip:** recorded after commit on `feature/moving_to_rust` (Z3e–g + model/transform analysis)

## Scope delivered

| Slice | Status |
|-------|--------|
| Z3e Dataset matching + progress/publication | Generated + bridge/Application re-exports |
| Draft accept / plan commit / LLM intake | Generated Args/Results; `commitSave` / `llmRank` typed |
| Z3g Explain / Near Miss / Blame | Generated; bridge re-exports |
| `MatchingProposalState.below_threshold` | Added to Rust (parity with Dataset / session View) |
| Typed RPC registry | Documented: keep string dispatch; no parallel TS registry; macro table deferred |
| Model/transform analysis | Exception register X-016–X-020; migration audit Matching section |

## Gates run

| Gate | Result |
|------|--------|
| `frontend/scripts/export-ts-types.sh` | OK |
| `npm run -w @dwhforge/application typecheck` | OK |
| `npm run -w @dwhforge/ui typecheck` | OK |
| `npm run -w @dwhforge/cli typecheck` | OK |
| `cargo test -p dwh-host --lib commands::matching` | 5/5 OK |
| Application Matching unit tests (`advanced`, `commitSave`, `runTrial`, …) | OK |

## Remaining limitations (not Z3 wire gaps)

- Session `*View` models (nullable tuples, nested metrics, FinalDiff ≠ merge) — **classified** X-016; Phase 1b for batch accept + FinalDiff authority.
- Fixture provenance demo tag — X-017; write refusal before Host.
- `mapKeyToken` dual algorithm — X-018; wire sends `string[]`.
- `adaptAdvancedSnapshot` / `buildEnrichment` — X-019 retain orchestration.
- `TupleBatchCommitReceipt` — X-020 LOCAL.
- Macro-generated command↔Args↔Result registry — deferred (tasks.md).

## Completeness claim

Z3 **Host DTO generation + direct consumption** for the authorized Matching/Join/Preview surfaces is complete. Unclassified structured RPC contracts for those surfaces are removed. Residual session Views are exception-registered, not untyped public RPC.
