# Tasks: Rust domain authority

Baseline review HEAD: `9b58af157ae03ecf024b0ba5725a0096a7f94657`.  
Phase 0 tip: `db7ebf0`. Phase 0.1 starts from that tip.  
ADR: [0056](../../../docs/adr/0056-rust-domain-authority.md).  
Reports: [phase0](../../../docs/plans/rust-domain-authority-phase0-report.md), [phase0.1](../../../docs/plans/rust-domain-authority-phase0.1-report.md).

**Architecture approved.** Phase 0 + 0.1 contract integration implemented. Phase 1 only after acceptance, one vertical slice at a time. Do not start Phase 2.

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

## 2. Phase 1 — reuse existing Rust (after Phase 0.1 acceptance)

- [ ] **1a** KeyMap validate/SCD/dirty-delta authority
- [ ] **1b** Batched matching accept+plan (shared registries/indexes once; plan ≠ save)
- [ ] **1c** Authoring graph-deps + caps
- [ ] **1d** Tuple mapping plan authority
- [ ] Close UI sole-authority gates for migrated rules
- [ ] Continue RPC surface narrowing with each vertical slice (not a broad SDK refactor)

## 3. Phase 2 — do not start

- [ ] Query edit/remove; mapping create/ApplyPlan; MappingCheck ops; acquired-eval; seed publish; CLI arity converge; further bridge bypass narrowing

## 4. Phase 3 — migration debt

- [ ] Remove superseded TS authority; Desktop/CLI equivalence; portable Electron; merge OpenSpec specs

## Explicit non-tasks

- Repository restructure; blanket TS→Rust port; stateful Rust editing sessions; MCP/browser/Docker; new product features
