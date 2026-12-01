# Matching authority residuals (open)

**Source:** former `docs/plans/matching-authority-residuals.md` (deleted as a completed audit shell; findings below remain open).  
**ADR:** [0056](../adr/0056-rust-domain-authority.md). OpenSpec: `openspec/changes/rust-domain-authority/`.

## Unresolved (non-authorizing TS still present; Host re-derives)

| ID | Topic | Notes |
|----|--------|--------|
| F-04 | Basic state/coverage | X-034 |
| F-05 | Policy constants | X-035 |
| F-06 | Post-expand state transition | X-036 |
| F-08 | Dataset overwrite/delta | X-038, deferred |
| F-09 | Acquired-eval | X-039, deferred |

F-07 advisory draft gates retained (X-037) by design.

## Done in prior waves (do not re-open without evidence)

- JOIN-bound writes Rust-authorized (authorize → merge classify → verify → tuple plan)
- F-01 TS-fabricated proposed candidate / state flip
- F-02/F-03 dead TS auto-accept/collect removed

## Exit

Close each residual with a Host/Application cutover, tests, and OpenSpec task check-off — not by restoring deleted TypeScript domain authority.
