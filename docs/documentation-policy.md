# Documentation policy

## Categories (only these)

| Path | Role |
|------|------|
| [`docs/adr/`](adr/) | Accepted architectural decisions that remain authoritative |
| [`docs/technical/`](technical/) | Implementation-relevant architecture, developer/ops docs, investigations, benchmarks |
| [`docs/plans/`](plans/) | Active future work, debt, unresolved questions, unfinished acceptance |
| [`docs/methodology/`](methodology/) | Implementation-independent theory (math, linkage, DQ, algorithms) |

Root of `docs/` holds only this policy and [`README.md`](README.md).

Repository **how-to-change** rules live outside `docs/` in [`../rules/`](../rules/) (tool-independent). Do not recreate policy under `docs/`.

Do **not** add `architecture/`, `development/`, `operations/`, `evidence/`, `product/`, `archive/`, or `adr/superseded/` (reserved for a later maturity stage).

## Classification

Every document has **one** primary purpose:

- Investigation / how the system works today → `technical/`
- Accepted durable decision → `adr/`
- Unfinished work → `plans/`
- Theory independent of DWHQuery code → `methodology/`

Do not duplicate entire documents across categories. Cross-reference instead.

## ADR rules

- Preserve existing ADR numbers; gaps are fine.
- Remove obsolete ADRs after extracting any still-valid requirements into current `technical/` or an Accepted ADR amendment.
- ADRs are not implementation diaries; OpenSpec tracks in-flight capability deltas.

## Cleanup

Delete completed plans, intermediate migration reports, superseded technical descriptions, and historical execution dumps. Do not archive them elsewhere — Git history retains them.

## Scope

This policy governs documentation layout only. It does not change application code, contracts, build, or runtime behavior.
