# Tasks: Rust domain authority

Baseline review HEAD: `9b58af157ae03ecf024b0ba5725a0096a7f94657` (`feature/moving_to_rust`).  
ADR: [0056](../../../docs/adr/0056-rust-domain-authority.md).  
Audit: [rust-domain-migration-audit.md](../../../docs/plans/rust-domain-migration-audit.md).  
Phase 0 report: [rust-domain-authority-phase0-report.md](../../../docs/plans/rust-domain-authority-phase0-report.md).

**Architecture approved.** Phase 0 authorized and implemented. Phase 1 only after Phase 0 acceptance, one vertical slice at a time. Do not start Phase 2. Do not restructure. Do not wholesale-migrate TypeScript.

## 0. Decision + audit lock

- [x] ADR-0056 Accepted and linked to this change
- [x] Validate audit against repo (paths, classifications, Rust reuse, UI/CLI gaps)
- [x] Scaffold OpenSpec change (`proposal` → `specs` → `design` → `tasks`)
- [x] AGENTS.md references architectural responsibility rules (ADR-0056)
- [x] Update audit companion with validation addendum + missing candidates
- [x] Architecture review approved (state ownership, strong typing, matching batch efficiency, TS duplication rules, Application SDK debt carry-forward, performance baseline)
- [x] Incorporate review clarifications into design.md / tasks.md / specs

## 1. Phase 0 — stabilize boundary (authorized)

### 1.0 Application SDK acceptance debt (carry forward; must not drop)

- [x] HostClient decoded-payload semantics (payloads containing `ok` are not transport envelopes)
- [x] Strong contract restoration for known opaque families
- [x] Reusable RPC wrapper consolidation (explicit context; no domain policy in generic transport)
- [x] Node Adapter lifecycle limitations documented / non-regressing (decoded-payload note; Electron unify deferred)
- [x] Portable Electron acceptance tracked (blocker or gate run) — **blocker: not re-run this session**
- [x] Outstanding regression verification run and reported (arch/typecheck/unit/types/fixtures; CLI/e2e/portable outstanding)

### 1.1 Baseline before runtime changes

- [x] Capture paired baseline: Query Editing responsiveness; Query Preview + JOIN diagnostics; Matching Commit; Mapping Save; RPC counts + bytes; startup + peak memory (methodology + available gate timings in baseline doc; HostProcess scenario timings deferred)
- [x] Record baseline test results and fixture identity
- [x] Record baseline commit SHA (`9b58af1`)

### 1.2 HostClient + RPC

- [x] Correct HostClient response / decoded-payload semantics + structured errors
- [x] Real adapter / dual-client tests (`createInvoker.test.ts`, hostRpc domain `{ok,log}`, hostClientIsolation)
- [x] Consolidate relevant shared RPC wrappers (`createInvoker` / host operations; bridge `activeHostClient` unwrap once)

### 1.3 Strong contracts

- [x] Generate strong contracts for Project, KeyMapDef, KeyMapEntry, KeyMapDirtyDelta, PgImportRegistry (+ necessary deps) via ts-rs
- [x] Remove opaque `unknown` / avoid `any` / `Record<string, unknown>` as public contracts for those families
- [x] Serde directional fixtures (ObjectTarget, transformations, skipped `root_path`, dirty-delta camelCase)
- [x] Contracts freshness CI (`npm run types:check`); negative compile tests where applicable (freshness gate; dedicated negative package not added)

### 1.4 Gates + report

- [x] Run focused and existing regression gates
- [x] Phase 0 implementation report: results, limitations, commit identifiers
- [x] No new crate/service; no arbitrary MCP RPC escape hatch; layout frozen

## 2. Phase 1 — reuse existing Rust (after Phase 0 acceptance only)

Each slice: individually reviewable; baseline SHA → implementation SHA; tests; limitations. New domain RPCs use Rust ts-rs types only. Snapshot editing stays Application/UI-owned.

- [ ] **1a** KeyMap effective columns/outputs, entry+SCD validation, dirty-delta at mutation boundary; any retained TS marked non-authoritative + reason + parity + removal/presentation-only
- [ ] **1b** Batched matching accept+plan: shared registries once, indexes once, no relocated per-decision loop; plan ≠ durable save; cut over `commitMatchingSession`; benchmarks
- [ ] **1c** Authoring graph-deps domain op (≠ compiler `direct_deps_ex`) + matching caps via Rust/`matching_caps`
- [ ] **1d** Tuple mapping plan authority (`keyMap/tupleMapping.ts`) aligned with ADR-0050/0051
- [ ] Close UI sole-authority gates for migrated rules — Rust still enforces

## 3. Phase 2 — subsequent verticals (do not start)

- [ ] Query edit/remove domain commands (draft-preserving; selection stays TS/UI)
- [ ] Mapping create / ApplyPlan / durable allocate-merge
- [ ] MappingCheck create/allow/frozen remap/freshness (`mappingCheck.ts` + service)
- [ ] Acquired-evaluation metrics/sampling (do not substitute dataset APIs)
- [ ] Seed publication distinct from source publisher
- [ ] CLI arity/schema rules converge on Rust; keep `DWHQ_ALLOW_*` at CLI
- [ ] Narrow UI `bridge.ts` bypasses so Desktop uses same domain commands as Application paths

## 4. Phase 3 — migration debt

- [ ] Remove superseded TS authoritative functions; document any temporary dual feedback per four-point rule
- [ ] Desktop/CLI equivalence for migrated commands
- [ ] Architecture gates for ownership/import rules as needed
- [ ] Full regression + portable Electron acceptance per ADR-0056
- [ ] Merge this delta into `openspec/specs/rust-domain-authority/spec.md` when change completes

## Explicit non-tasks

- Repository restructure
- Blanket Application→Rust port
- Stateful Rust editing sessions (unless separately approved)
- Phase 2+ implementation in this authorization
- MCP/browser/Docker
- New product features
