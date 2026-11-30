# Tasks: Rust domain authority

Baseline review HEAD: `9b58af157ae03ecf024b0ba5725a0096a7f94657`.  
Phase 0 tip: `db7ebf0`. Phase 0.1 starts from that tip.  
ADR: [0056](../../../docs/adr/0056-rust-domain-authority.md).  
Reports: [phase0](../../../docs/plans/rust-domain-authority-phase0-report.md), [phase0.1](../../../docs/plans/rust-domain-authority-phase0.1-report.md).

**Architecture approved.** Phase 0 + 0.1 shipped. **Zero manual domain mapping** audit delivered for review — supersedes retaining `toWire` as the default. **Phase 1a+ domain migration SUSPENDED** until the model-boundary audit is accepted. Do not start Phase 2.

Zero-mapping docs: [audit](../../../docs/plans/zero-manual-domain-mapping-audit.md), [exceptions](../../../docs/plans/zero-manual-domain-mapping-exceptions.md), [plan](../../../docs/plans/zero-manual-domain-mapping-plan.md).

## 0. Decision + audit lock

- [x] ADR-0056 Accepted and linked
- [x] Validate audit; OpenSpec scaffold; AGENTS.md; review clarifications

## 1. Phase 0 — stabilize boundary

### 1.0 Application SDK acceptance debt

- [x] HostClient decoded-payload semantics
- [x] Strong contract **generation** for opaque families
- [ ] Reusable RPC wrapper consolidation — **partial** (createInvoker + typed save/keymap builders in 0.1; bridge surface + Electron/Node Adapter unify deferred to Phase 1/2 slices)
- [x] Node Adapter lifecycle documented / non-regressing (decoded-payload note)
- [ ] Portable Electron acceptance — **blocker / not green**
- [x] Outstanding regression verification reported (with honest blockers)

### 1.1 Baseline before runtime changes

- [x] Gate timings + CLI `--help` warm median (Phase 0 doc)
- [ ] Full paired HostProcess Preview/JOIN/Matching/Mapping Save — **pending** (methodology in Phase 0; FakeHost Matching + wire JSON bytes in 0.1; live HostProcess still pending)
- [x] Record baseline commit SHA

### 1.2 HostClient + RPC

- [x] Correct HostClient decoded-payload semantics + tests
- [x] Dual-client / domain `{ok,log}` tests
- [ ] Full RPC wrapper consolidation — **partial** (see 1.0)

### 1.3 Strong contracts

- [x] Generate strong contracts via ts-rs; remove `unknown` opaqueWire
- [x] Serde fixtures (Phase 0 + shared Phase 0.1 JSON)
- [x] Contracts freshness CI
- [x] Negative TypeScript compile cases (Phase 0.1 `contractNegative.ts`)
- [x] Explicit Application→wire conversions; remove unchecked Project/KeyMap casts (Phase 0.1)

### 1.4 Gates + report

- [x] Phase 0 gates + report (with later status corrections)
- [x] Phase 0.1 integration report + usable baseline JSON
- [x] No new crate/service; layout frozen

## 1.5 Zero manual domain mapping (gate before Phase 1)

- [x] Model-boundary audit (generated vs handwritten vs mappers vs ts-rs limits)
- [x] Exception register (ELIMINATE / GENERATE / MOVE / RETAIN)
- [x] Ordered plan (Z1 Wire-as-document → delete toWire; Z2–Z4 generate/move; Z5 resume Phase 1)
- [x] ADR-0056 + AGENTS.md + OpenSpec updated with zero-mapping principle
- [x] Owner review of audit / exceptions / plan (approved @ `433c5d3` + Z1 plan corrections)
- [x] **Z1** Wire-as-document; eliminate Application parallel IR; **delete `toWire.ts`**; export Rust constants/defaults; eliminate `migrateProject` domain migration; shared Application save/preview/describe; no handwritten Rust-default scatter — [report](../../../docs/plans/rust-domain-authority-z1-report.md)
- [x] **Z2** Eliminate dirtyDelta/pgImport duplicates; generate pg-import DTOs; bridge consumes generated Scan/Diagnose/Commit args; ScanHit composes PgRelationSnapshot via flatten — [report](../../../docs/plans/rust-domain-authority-z1-z2-verification.md)
- [x] **Z3** Generate Matching / Join / Preview Host DTOs; investigate command→req/res type registry via existing export bins (authorized after Z2 corrections)
  - [x] Z3a — `MatchingCapsDto` + `MATCHING_CAPS` constants; `KeyMapReadResult` → generated DTO; no parallel TS caps
  - [x] Z3b — MatchingPlan + MatchingRetrieveResult (+ nested wire types); DatasetMatchingPlan aliases MatchingPlan
  - [x] Z3c — Fuzzy + JoinTuple + Suggest (+ PreviewResult/ColumnMetadata)
  - [x] Z3d — Advanced acquire/verify/lookup (structify verify/lookup results; export snapshot/args)
  - [x] Z3e — Dataset matching + progress/publication + draft accept / plan commit / LLM intake
  - [x] Z3f — Join prepare/diagnostics DTOs (helpers retained in joinHost.ts)
  - [x] Z3g — explain/near-miss/blame (`JoinKeySide`, `JoinKeyTuple`, Explain/Blame/NearMiss)
  - [x] Command registry: **open infrastructure task** — keep string Host dispatch; typed Args/Result via `export_ts_host`; no parallel TS registry; no dispatcher rewrite merely for typing. Macro `HostCommand`↔Args↔Result optional later.
- [x] **Z4** Annotation polish + identity allocation + ObjectTarget/`root_path` documentation (X-014/015/021/022); Matching provenance/revision/nullable commit corrections
  - [x] X-015 MappingCheck optional attrs
  - [x] X-014 identity allocation decision (client mint; no UUID RPC)
  - [x] X-021 ObjectTarget pinned TS type retained (custom Serde)
  - [x] X-022 `root_path` skip_serializing documented
  - [x] Matching: Fixture provenance, revision semantics, scoped nullable registries (see Phase 1 handoff)
  - [x] Phase 1 handoff plan written — [rust-domain-authority-phase1-handoff.md](../../../docs/plans/rust-domain-authority-phase1-handoff.md)

## 2. Phase 1 — reuse existing Rust

Plan: [phase1-handoff](../../../docs/plans/rust-domain-authority-phase1-handoff.md).  
**1b plan (approved):** [phase1b-plan](../../../docs/plans/rust-domain-authority-phase1b-plan.md). Baseline `10e6ce5`.

- [x] **1a** KeyMap validate/SCD/dirty-delta authority — architecturally accepted (Final Review)
- [ ] **1b** Matching domain authority — **authorized**; implement slices 0→7 per phase1b-plan
  - [x] Slice 0 — docs / OpenSpec (this checklist + plan land)
  - [x] Slice 1 — eliminate verified-dead Save / trial / joinLens surfaces; preserve Basic/Advanced/Dataset
  - [x] Slice 2 — auto vs manual confirm eligibility matrix in Rust
  - [x] Slice 3 — process-local Host run cache (bounds, cancel/supersede install guard, multi-tab)
  - [x] Slice 4 — commit-plan → Phase 1a KeyMap dirty delta; Saved only after persist; receipts bind decision set
  - [x] Slice 5 — LLM Host registry registration; generated observational contracts; shrink Views
  - [x] Slice 6 — Basic/Advanced/Dataset invariant ownership audit (no scorer unify)
  - [x] Slice 7 — acceptance matrix, 10/100/1000 measurements, Desktop/CLI, completion report + SHA — [report](../../../docs/plans/rust-domain-authority-phase1b-completion.md)
- [ ] **Phase E — Matching authority final audit** — [report](../../../docs/plans/rust-domain-authority-matching-final-audit.md). **Findings delivered; NOT closed.** JOIN-bound writes are Rust-authorized end to end (authorize → merge classify → verify → tuple plan). Fixed in audit: F-01 (TS-fabricated proposed candidate / state flip), F-02/F-03 (dead TS auto-accept/collect deleted). **Unresolved VIOLATIONS (non-authorizing; Host re-derives):** F-04 Basic state/coverage (X-034), F-05 policy constants (X-035), F-06 post-expand state transition (X-036), F-08 Dataset overwrite/delta (X-038, deferred), F-09 acquired-eval (X-039, deferred). F-07 advisory draft gates retained (X-037)
- [x] **Phase H (Matching slice) — cleanup documentation** — exception register updated (X-016/X-019 status; X-034…X-039 added); audit report; targeted safe deletes
- [ ] **1c** Authoring graph-deps + caps — **do not start** until 1b reviewed (note: graph cutover below is already checked/implemented in tree; formal 1c acceptance not recorded here)
- [x] **1d** Tuple mapping plan authority — delivered with Phase D (`mapping_tuple_plan`)
- [ ] Close UI sole-authority gates for migrated rules — Matching: advisory draft mirrors remain (X-037); not yet Host-sole
- [ ] Continue RPC surface narrowing with each vertical slice (not a broad SDK refactor); new RPCs ship with ts-rs types only

## 3. Phase 2 — do not start

- [x] Query edit/remove via Host `query_edit` (Rust authority; TS `operations.ts` deleted); typed Host client (`HostCommandMap`) + `host_api_info` compat handshake (CLI) — see exceptions X-024..X-026
- [x] Graph Authority consumer cutover — `graphDeps.ts` deleted; `graph_project` edges / `upstreamKeyMaps` / `basis` + revision-bound `graphEvidence.ts` (throws on missing/stale; no TS fallback) — X-026
- [x] **Phase D Mapping domain** — tuple mapping plan, ApplyPlan prepare/commit/join bindings, Mapping create plan/gates, MappingCheck gates/confirm-remap in Rust; Host `mapping_tuple_plan` / `mapping_apply_plan` / `mapping_create_plan` / `mapping_check_gate`; TS `applyPlan.ts` + `tupleMapping.ts` deleted; retained TS classified in exceptions X-027 (VIOLATIONs: `normalizeAttrsProjection`, `applyNormalizeToWorkspace`)
- [ ] Acquired-eval; seed publish; CLI arity converge; further bridge bypass narrowing; remaining X-027 VIOLATIONs (check-projection edit op, NormalizeKey mutation)

## 4. Phase 3 — migration debt

- [ ] Remove superseded TS authority; Desktop/CLI equivalence; portable Electron; merge OpenSpec specs

## Explicit non-tasks

- Repository restructure; blanket TS→Rust port; stateful Rust editing sessions; MCP/browser/Docker; new product features
