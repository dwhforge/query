# Phase 1b remediation report (review response)

**Reviewed HEAD (accepted items):** `1779b211c6bbf564a273b5d42c9c3afb6bc60b00`  
**Remediation status:** In working tree on top of that tip — **not yet committed**.  
**Phase 1c / 1d / 2:** not started. No new crates/services. No full Tuple Mapping migration.

---

## Verdict

Second-review P1s for Basic authorization, JOIN merge authority, candidate registration, and manual lookup allowlist install are implemented and covered by Host unit tests. Desktop Save workflow measurements and residual TS FinalDiff preview deletion remain acceptance debt (unchanged from prior remediation).

---

## Accepted at `1779b211` (unchanged)

| Item | Status |
|------|--------|
| Host-minted run identity | Done |
| Independent evidence revisions | Done |
| No production snapshot/report echo | Done |
| Basic + Advanced evidence cache | Done |
| Advanced Save authorization cutover | Done |
| Oversized-run refusal + install failures | Done |

---

## Second-review P1 inventory

| Item | Status | Notes |
|------|--------|-------|
| Complete Basic authorization | **Done** | `matching_authorize_basic_save` rebuilds proposals from cached `JoinTupleReport` with producer scores; classifies Proposed/Ambiguous/BelowThreshold/IncompleteSearch using cutoff + `MATCHING_AMBIGUITY_GAP` + completeness (mirrors `adaptBasicReport`); `accept_draft_decision` + confirmMode; merge classify on same path |
| Complete Matching merge authority | **Done** | JOIN Basic/Advanced authorize call `plan_bulk_confirm` + `commit_blocked_reason`; `ok=false` / empty materialized on needs_explicit_replace / stale / conflict; explicit replace keys unblock; Mapping + Apply preserved (not dirty-delta / not Phase 1d) |
| Fix candidate registration | **Done** | `matching_register_run_candidates` installs into cached registry, binds proposal allowlists after `matching_pair_evidence`, bumps `evidence_revision`; subsequent authorize requires new revision |
| Fix manual lookup authorization | **Done** | Authorize mutates cache: page membership → install candidate into registry + proposal allowlist → `accept_draft`; page check alone is insufficient |

---

## Acceptance

| Check | Result |
|-------|--------|
| `forged_host_tests` (incl. basic authorize, register, lookup install, merge replace) | Pass (11/11) |
| Application `advanced.test` | Pass |
| `npm run types:generate` | Pass |
| Desktop Basic/Advanced Save e2e + RPC/bytes/latency/RSS 10/100/1000 | **Not executed** |
| CLI/Desktop full regression matrix | **Not executed** |

---

## Residual (not blocking these P1s)

1. No Desktop workflow measurement package.
2. TS `buildFinalDiff` / `advancedHighConfidenceIds` remain preview-only; Save SoT is Host authorize.
3. Remediation not committed — no single tip SHA until commit.

## Next for acceptance

1. Commit remediation; pin tip SHA.
2. Run Desktop Basic + Advanced Find Matches → Save; capture RPC/bytes/latency/RSS at 10/100/1000.
3. Optionally thin-wrap remaining TS FinalDiff preview once UI consumes Host FinalDiff for display.
4. Re-run agreed CLI/Desktop regressions.
