# Phase 1b — Basic / Advanced / Dataset invariant ownership audit

**Status:** Delivered with Phase 1b Slice 6.  
**Policy:** [ADR-0056](../adr/0056-rust-domain-authority.md), [phase1b-plan §7](rust-domain-authority-phase1b-plan.md).  
**Claim discipline:** 1b does **not** claim complete Matching domain authority while Dataset overwrite/scorer/acquired-eval remain deferred.

Citations use `path:symbol` (approximate line bands may drift).

---

## Ownership matrix

| Invariant | Basic | Advanced | Dataset | 1b status |
|-----------|-------|----------|---------|-----------|
| Hard constraints / null identity refuse | Rust `key_match` + JOIN tuple acquire; TS `confirmTupleMapping` (`packages/application/src/lib/joinLensConfirm.ts`) gates materializable blanks before Save | Rust `matching_retrieve` / `matching_join` hard-constraint filter (`dwh-engine/src/matching/retrieve.rs`, `matching_join.rs`); Host verify re-checks outputs | Rust SQL hard filter in `matching_dataset.rs` (~L191–312); confirm refuses conflicting LEFT attrs (`dataset_matching_decide`) | **Rust primary** for evaluate/retrieve; TS presentation blanks for JOIN Apply |
| Decision eligibility (manual vs automatic) | TS high-confidence selection (`basic.ts` / `tupleBatchHighConfidenceTarget`); Host `accept_draft_decision` + `MatchingConfirmMode` (`validate.rs`) | TS `advancedHighConfidenceIds`; Host same eligibility matrix | DuckDB-held `dataset_matching_decide` / `confirm_unambiguous` | **1b Host SoT** for JOIN confirm modes; Dataset already Rust-held |
| Search incomplete / below-threshold auto refuse | TS blocks incomplete in confidence helpers; Host automatic mode refuses | Same | Dataset states include `below_threshold` / incomplete via SQL | **1b Host** auto codes; TS producer filters retained for UX |
| Merge / blank overwrite / explicit replace | JOIN Apply path (`handleAcceptTuplesFromLens`) — not `classify_merge` | Same JOIN Apply after verify | Dataset publish / approved page; overwrite policy separate | **JOIN → Host `classify_merge` + dirty delta** for Mapping commit-plan; Dataset overwrite **deferred** (explicit) |
| Demo / fixture write refuse | TS `matchingWriteRefusal` (`executionPolicy.ts`); Host `DemoEvidenceRefused` | Same | Dataset has no fixture provenance path | **Host + TS** (dual gate; Host authoritative for accept_draft) |
| Finish-review / checkpoint | n/a (JOIN Apply receipt) | n/a | Rust `matching_progress` checkpoint / restore | **Already Rust** (Dataset) |
| Scorer / threshold policy | Rust `key_match` defaults (0.88 / 0.03 mirrored in TS batch constants) | Rust `retrieve` field_score | SQL jaro in dataset evaluate | **Deferred unify** |
| Acquired-eval / setEvaluation | n/a | n/a | TS `setEvaluation` / estimate sampling | **Deferred Phase 2** |
| Publication | n/a | n/a | Rust `matching_publication` / publish_source | **Already Rust** |
| Run evidence cache | Host process-local cache after Basic fuzzy? (Basic uses join_fuzzy — cache install on `matching_acquire_join` only) | Host cache on Advanced acquire | Dataset DuckDB run tables | **1b Advanced (+ acquire path)**; Basic fuzzy separate |
| LLM expansion materializable outputs | Allowlist widen via Host `matching_register_run_candidates` when run cached | Same | n/a | **1b Host registry**; no `cand:expand:*` TS fabrication |
| Commit-plan → KeyMap dirty delta | Host `matching_plan_commit` → `merge_items_to_dirty_delta` | Same | Dataset publish path separate | **1b Host**; JOIN Apply remains Apply-based Save |

---

## Deferred (must not be claimed as 1b authority)

1. Dataset scorer unification with Basic/Advanced.
2. Dataset acquired-eval / `setEvaluation` migration to Rust.
3. Dataset blank-overwrite / explicit-replace alignment with `classify_merge`.
4. Basic JOIN fuzzy producer installing into the Matching run cache (optional follow-on).

---

## Supported workflows preserved

- JOIN Find Matches Basic + Advanced live review/Save (Apply path).
- Dataset Matching evaluate / decide / publish / checkpoint.
- Suggest Right / Lens interactive review.
- Demo fixtures (observational only; write refused).
