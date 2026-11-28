# Phase 1 handoff — ordered implementation plan

**Prerequisite:** Z4 + this plan reviewed. **Do not begin Phase 1 until authorized.**  
**Baseline after Z3/Z4 tip:** see verification commits in [rust-domain-authority-z3-verification.md](rust-domain-authority-z3-verification.md) and Z4 note below.  
Companions: [migration audit](rust-domain-migration-audit.md), [exception register](zero-manual-domain-mapping-exceptions.md), ADR-0056.

## Non-goals

- Repository restructure; new runtime/process layers; parallel TS domain IR; dispatcher rewrite solely for typing.

## Typed RPC registry (open infrastructure)

Keep command→request→response registry as an **open infra task**. Prefer maximizing `export_ts` / `export_ts_host`. Do **not** introduce a manually maintained TypeScript command registry. A Rust `HostCommand` enum + generated map may land later without rewriting lane/auth semantics in the same slice.

---

## Phase 1a — KeyMap authority

| Item | Detail |
|------|--------|
| Owner | `dwh-pipeline` / Host keymap commands |
| Scope | Effective columns/outputs, SCD parse/validate, dirty-delta semantics, write-boundary checks (X-009 demote UI sole authority) |
| Exit | Host refuses invalid writes; UI messaging only; generated contracts for any new DTOs |
| Suspend | Until Z4 + this plan reviewed |

## Phase 1b — Matching domain authority and batched commit

Not merely batching existing per-decision RPCs. Domain state ownership:

1. **Candidate eligibility** — proposed/alternative membership, allowlists (from X-019).
2. **Proposal state transitions** — incomplete search, below-threshold, stale, confirmed_in_draft (Host SoT).
3. **Search completeness** — acquisition `complete` / truncation; stop TS reinvention.
4. **Coverage / evidence metrics** — shortlist omission, competitor counts from Host.
5. **Run / revision binding** — evidence_revision parity for proposed **and** alternatives; semantic revision; refuse forged proposals (tests in `validate.rs`).
6. **Materialization eligibility** — string Mapping values vs nullable observational evidence; scoped registries; Fixture provenance → `DemoEvidenceRefused` (X-017).
7. **Batched accept+plan** — shared registries/indexes once; plan ≠ save; O(D×B) eliminated.
8. **FinalDiff** — align with `MatchingMergeOutcome` or demote to non-authoritative UI (X-016).

| Exit | One Host command (or cohesive pair) returns merge items + blocked reason; adapt/enrichment are UI install only; demo/fixture cannot write |

## Phase 1c — Authoring graph semantics

| Item | Detail |
|------|--------|
| Scope | Authoring deps vs compiler deps (`directUpstreamQueryIds` vs `direct_deps_ex`); caps constants already generated |
| Exit | Explicit dual-context tests; no silent substitution |

## Phase 1d — Tuple Mapping authority

| Item | Detail |
|------|--------|
| Scope | `tupleMapping.ts` plan/batch overwrite refusal → Rust |
| Exit | Host-owned plan; generated types from day one |

---

## Suggested order after authorization

1a → 1b (Matching ownership first if Matching drift is highest) → 1c → 1d, or 1a then 1d if Mapping Save risk dominates. Each slice: baseline SHA, tests, no new manual domain mappers.
