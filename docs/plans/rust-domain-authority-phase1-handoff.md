# Phase 1 handoff — ordered implementation plan

**Status:** Phase **1a** architecturally accepted. Phase **1b** authorized for implementation.  
**1b baseline:** `10e6ce5f3ff1ef8f5b1b05cccb6cb775ae01ad37`  
**1b plan:** [rust-domain-authority-phase1b-plan.md](rust-domain-authority-phase1b-plan.md)  
Companions: [migration audit](rust-domain-migration-audit.md), [exception register](zero-manual-domain-mapping-exceptions.md), ADR-0056.

## Non-goals

- Repository restructure; new runtime/process layers; parallel TS domain IR; dispatcher rewrite solely for typing.
- Phase 1c / 1d / Phase 2 until each is separately reviewed after 1b completion.

## Typed RPC registry (open infrastructure)

Keep command→request→response registry as an **open infra task**. Prefer maximizing `export_ts` / `export_ts_host`. Do **not** introduce a manually maintained TypeScript command registry.

---

## Phase 1a — KeyMap authority

| Item | Detail |
|------|--------|
| Owner | `dwh-pipeline` / Host keymap commands |
| Scope | Effective columns/outputs, SCD parse/validate, dirty-delta, native PG writer, in-TX optimistic concurrency, TLS-aware DSN |
| Exit | **Accepted** (Final Review) |

## Phase 1b — Matching domain authority

**Delivered for review:** [phase1b-completion](rust-domain-authority-phase1b-completion.md), [invariant audit](rust-domain-authority-phase1b-invariant-audit.md).  
See [phase1b-plan](rust-domain-authority-phase1b-plan.md). Summary:

1. Eliminate verified-dead `commitSave` / related surfaces (do not port).
2. Auto vs manual confirmation eligibility (incomplete/below-threshold block **automatic** claims only).
3. Process-local Host run cache (evidence-focused; run-count + memory bounds; no late install into cancelled runs).
4. Commit-plan → Phase 1a KeyMap dirty delta; Saved only after persist; receipts bind decision set + delta.
5. LLM rank/expand via Host registry registration (no TS-minted materializable values).
6. Dataset invariant ownership audit; scorer unify / acquired-eval deferred.
7. Generated observational + materializable contracts; no parallel domain IR.

| Exit | Slices 0–7 complete; completion report with tested SHA + measurements; no claim of full Matching authority beyond audited invariants |

## Phase 1c — Authoring graph semantics

| Item | Detail |
|------|--------|
| Scope | Authoring deps vs compiler deps; caps already generated |
| Gate | After 1b review |

## Phase 1d — Tuple Mapping authority

| Item | Detail |
|------|--------|
| Scope | `tupleMapping.ts` plan/batch overwrite refusal → Rust |
| Gate | After 1b review |

---

## Order

1a (done) → **1b (in progress)** → 1c → 1d. Each slice: baseline SHA, implementation SHA, tests, unresolved limitations.
