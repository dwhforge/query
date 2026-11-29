# Phase 1b remediation report (third review response)

**Reviewed HEAD:** `2b72b9cddf3ce3ecd390dce2cbd1b6b9c1fd4d28`  
**Remediation status:** In working tree on top of that tip — **not yet committed**.  
**Phase 1c / 1d / 2:** not started.

---

## Accepted at `2b72b9c`

- Basic production authorization integration
- JOIN merge classification in Basic and Advanced Save
- Explicit replacement consent in authorization
- Cached candidate registry mutation
- Manual lookup allowlist installation

---

## Third-review P1 inventory

| Item | Status | Notes |
|------|--------|-------|
| Supplementary evidence freshness | **Done** | `validate_acquisition_freshness` compares plan + acquisition only. Verify resolves candidates from cached expected registry; re-validates source/target identities, outputs, hard constraints via `matching_pair_evidence`. Automatic still requires deterministic shortlist presence. Workflow test: register → authorize → verify with divergent retrieval. |
| Merge state ↔ Apply Mapping state | **Done** | Save authorize uses `projectMatchingBaseline(current workspace)` for mapBaseline=mapLive (same rows Apply mutates). Mapping tab dirty/localDraft still refuses Apply (Phase 1a concurrency). |
| Rust UI FinalDiff + auto-eligible | **Done** | Host `matching_auto_eligible` / `matching_basic_auto_eligible` populate `hostAutoEligibleIds` after Evaluate. Review Changes / Save populate `hostFinalDiff` from Host authorize. TS `buildFinalDiff` / high-confidence algorithms removed (Host-only). |
| Generated domain cutover | **Partial** | `MatchingFinalDiffRow` is contracts-only. Candidate/Proposal Views remain UI compositions over contracts (nullable display). Further View field deletion continues next pass. |

---

## Acceptance

| Check | Result |
|-------|--------|
| Host `forged_host_tests` (incl. authorize→register→verify workflow) | Pass |
| Application matching unit (basic/advanced/reviewLogic) | Pass after Host-SoT test cutover |
| Desktop/CLI e2e matrix + RPC/bytes/latency/RSS 10/100/1000 | **Not executed** this pass |
| Exact tip SHA | Uncommitted working tree on `2b72b9c` |

## Next for acceptance

1. Commit remediation; pin tip SHA.
2. Run Desktop Basic + Advanced workflows listed in the review (manual/auto/lookup/expand/replace/stale/conflict/multi-tab).
3. Run Desktop + CLI regression suites; capture measurements.
4. Finish residual View field cutover where display still redeclares wire-equivalent domain fields.
