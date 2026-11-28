# Tasks: Rust domain authority

Baseline: `bf7d018e9c8b016328ff58083e710e68bc8f2377` (`feature/moving_to_rust`).  
ADR: [0056](../../../docs/adr/0056-rust-domain-authority.md).  
Audit: [rust-domain-migration-audit.md](../../../docs/plans/rust-domain-migration-audit.md).

**Gate:** validated audit + this OpenSpec reviewed before runtime slices. Do not wholesale-migrate TypeScript.

## 0. Decision + audit lock

- [x] ADR-0056 Accepted and linked to this change
- [x] Validate audit against HEAD `bf7d018` (paths, classifications, Rust reuse, UI/CLI gaps)
- [x] Scaffold OpenSpec change (`proposal` → `specs` → `design` → `tasks`)
- [x] AGENTS.md references architectural responsibility rules (ADR-0056)
- [x] Update audit companion with validation addendum + missing candidates
- [ ] Owner review of validated findings + Phase 0 / first Phase 1 slice plan (no runtime until approved)

## 1. Phase 0 — stabilize boundary

- [ ] HostClient decoded-payload semantics + structured errors + real adapter tests
- [ ] Generate strong contracts for Project, KeyMapDef, KeyMapEntry, KeyMapDirtyDelta, PgImportRegistry (+ necessary deps); remove opaque `unknown` for those families
- [ ] Serde directional fixtures (ObjectTarget, transformations, skipped `root_path`, legacy load)
- [ ] Contracts freshness CI; negative compile tests where applicable
- [ ] Capture performance baselines (RPC counts/bytes, startup, preview, JOIN, matching, mapping save, memory)
- [ ] No new crate/service; no arbitrary MCP RPC escape hatch

## 2. Phase 1 — reuse existing Rust (first vertical slices)

Implement only after Phase 0 review; one slice at a time with before/after SHA notes.

- [ ] **1a** KeyMap effective columns/outputs, entry+SCD validation, dirty-delta at mutation boundary; demote TS/UI to non-authoritative draft feedback with parity tests
- [ ] **1b** Batched matching accept+plan Host command reusing `accept_draft_decision` + `plan_bulk_confirm`; cut over `commitMatchingSession`; benchmarks
- [ ] **1c** Authoring graph-deps domain op (distinct from compiler `direct_deps_ex`) + matching caps via Rust/`matching_caps`
- [ ] **1d** Tuple mapping plan authority (`keyMap/tupleMapping.ts`) aligned with ADR-0050/0051
- [ ] Close UI sole-authority gates for migrated rules (`keyMapQuery`, edit-store delta as sole check) — Rust still enforces

## 3. Phase 2 — subsequent verticals (backlog; not start-all-at-once)

- [ ] Query edit/remove domain commands (draft-preserving; selection stays TS/UI)
- [ ] Mapping create / ApplyPlan / durable allocate-merge
- [ ] MappingCheck create/allow/frozen remap/freshness (`mappingCheck.ts` + service)
- [ ] Acquired-evaluation metrics/sampling (do not substitute dataset APIs)
- [ ] Seed publication distinct from source publisher
- [ ] CLI arity/schema rules converge on Rust; keep `DWHQ_ALLOW_*` at CLI
- [ ] Narrow UI `bridge.ts` bypasses so Desktop uses same domain commands as Application paths

## 4. Phase 3 — migration debt

- [ ] Remove superseded TS authoritative functions; document any temporary dual feedback
- [ ] Desktop/CLI equivalence for migrated commands
- [ ] Architecture gates for ownership/import rules as needed
- [ ] Full regression + portable Electron acceptance per ADR-0056
- [ ] Merge this delta into `openspec/specs/rust-domain-authority/spec.md` when change completes

## Explicit non-tasks

- Repository restructure
- Blanket Application→Rust port
- MCP/browser/Docker
- New product features
