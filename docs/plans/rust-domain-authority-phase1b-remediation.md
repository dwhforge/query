# Phase 1b remediation report (review response)

**Reviewed HEAD (rejected as complete):** `10b214f80e1b616ade191494a4b976b6babb370e`  
**Remediation status:** In working tree on top of that tip — **not yet committed**. Treat tested implementation as **uncommitted tree after `10b214f`** (see file inventory below) until a remediation commit is cut.  
**Phase 1c / 1d / 2:** not started. No new crates/services.

---

## Verdict

Phase 1b production cutover progressed substantially but **is still not fully accepted-complete** until Desktop Save workflow measurements and residual View deletions land. Host-owned identity, cache-authoritative verify/lookup, authorize-on-Save, FinalDiff/auto APIs, and Basic minting are wired; some TS preview algorithms and View compositions remain.

---

## P1 inventory

| Item | Status | Notes |
|------|--------|-------|
| 1. Host-minted runId + independent evidenceRevision | **Done** | `MatchingRunCache::begin_acquire` / `mint_identity`; acquire ignores client identity; retrieve stamps `evidence_revision` independently of `semantic_revision`. Basic: `matchingSessionId` → Host mint on `join_key_fuzzy_suggest`. |
| 2. Cached evidence authoritative; no snapshot echo | **Done** | `expectedSnapshot` / `expectedReport` removed from production contracts. Verify/lookup resolve cache only. Install failures surface (`try_install` Err). |
| 3. Integrate commit authority into JOIN Save | **Done (JOIN path)** | `matching_authorize_join_save` → accept_draft + FinalDiff; Advanced Save calls authorize then freshness verify then Apply. Dirty-delta remains Mapping-only (`matching_plan_commit`), not forced onto JOIN Apply. |
| 4. FinalDiff + auto eligibility in Rust | **Partial** | Rust `finalize.rs` + Host `matching_auto_eligible` / authorize FinalDiff. UI still previews via TS `buildFinalDiff` / `advancedHighConfidenceIds` (documented preview-only); Save uses Host authorize + confirmMode. |
| 5. Bind commit to Host evidence | **Done** | Authorize loads cache; verify ignores client outputValues as SoT; Basic verify uses cached report. |
| 6. LLM expansion | **Preserved** | `matching_register_run_candidates` unchanged; semanticExpand registration path retained. |
| 7. Generated Views | **Partial** | New FinalDiff/Authorize contracts generated. `Matching*View` still UI compositions; comments clarify contracts ownership. Coverage/proposal projection still adapted in TS. |

## P2 cache

| Item | Status |
|------|--------|
| Oversized single snapshot refuse | Done (`Oversized`) |
| Install failure not silent | Done (api surfaces Err) |
| Session metadata / late install | Existing generation gates retained |
| Avoid full clone where practical | `with_snapshot` added; get still clones for verify |
| Serialized size ≠ RSS | Documented in caps; RSS workflow measure **not** re-run |

## Acceptance

| Check | Result |
|-------|--------|
| `matching_advanced_join` (incl. ApplyKeyMap `columns` fixture) | Pass (11/11) when run alone |
| `join_tuple_suggest` Basic mint + cache verify | Pass |
| `matching_run_cache` unit | Pass |
| `matching::finalize` unit | Pass |
| Application `advanced.test` / Matching unit | Pass (after test cutover) |
| Desktop Basic/Advanced Save e2e + RPC/bytes/latency/RSS 10/100/1000 | **Not executed** this remediation |
| CLI/Desktop full regression matrix | **Not executed** |

## File-level ownership / deletion notes

**Added**

- `backend/crates/dwh-engine/src/matching/finalize.rs` — FinalDiff, auto-eligible, authorize_decisions
- contracts: `MatchingAuthorize*`, `MatchingAutoEligible*`, `MatchingFinalDiff*`

**Cut over (no dual production protocol)**

- Removed client `advancedRunIdentity` minting
- Removed `expectedSnapshot` / `expectedReport` from live verify/lookup
- Advanced Save: authorize → verify → Apply

**Still TS-owned (preview / orchestration)**

- `buildFinalDiff` / `advancedHighConfidenceIds` (preview; Save SoT is Host)
- `Matching*View` UI compositions + adapt paths
- JOIN Apply orchestration (`handleAcceptTuplesFromLens`)

**Not deleted yet (still referenced for preview)**

- `packages/application/src/matching/reviewLogic.ts` `buildFinalDiff`
- `advancedHighConfidenceIds` body (mirror of Rust policy)

## Honest gaps vs review acceptance

1. No Desktop workflow measurement package (RPC counts / bytes / wall / RSS).
2. TS FinalDiff / high-confidence preview not deleted after cutover.
3. View domain fields not fully replaced by generated-only compositions.
4. Remediation not committed — no single tip SHA until commit.

## Next for acceptance

1. Commit remediation; pin tip SHA.
2. Run Desktop Basic + Advanced Find Matches → Save; capture RPC/bytes/latency/RSS at 10/100/1000.
3. Delete or thin-wrap remaining TS domain duplicates once UI consumes Host FinalDiff / auto-eligible RPCs for display.
4. Re-run agreed CLI/Desktop regressions.
