# Matching authority — final audit (Phase E) + cleanup (Phase H)

**Policy:** [ADR-0056](../adr/0056-rust-domain-authority.md), [ADR-0057](../adr/0057-canonical-domain-no-dual-representation.md).  
**Scope:** `packages/application/src/matching/**`, `packages/application/src/lib/joinLens*`, `packages/ui/src/app/matching/**` (shims), `packages/ui/src/components/{MatchingWorkspace,FindRightDialog,JoinLens*,matching/*}`, Rust `dwh-engine/src/matching/**` + `dwh-host/src/commands/matching.rs`.  
**Prior art:** [phase1b-invariant-audit](rust-domain-authority-phase1b-invariant-audit.md), [phase1b-completion](rust-domain-authority-phase1b-completion.md), [exceptions register](zero-manual-domain-mapping-exceptions.md) (X-016, X-019).  
**Non-goal honored:** no second matching engine; no Rust or product-behavior rewrite.

Owner legend: **Rust** · **Orchestration** (Application sequencing, no domain decision) · **Presentation** (UI/draft/projection, non-authorizing) · **VIOLATION** (TS decides something Rust owns or duplicates a Rust rule).

---

## 1. Verdict

**TypeScript no longer independently authorizes any JOIN-bound durable Matching write.** Every Save path crosses a Rust gate before bytes change:

| Step | Authority | Evidence |
|------|-----------|----------|
| Auto/bulk eligibility ids | Rust | `matching_auto_eligible`, `matching_basic_auto_eligible` → `advanced_auto_eligible_proposal_ids`; TS only intersects with untouched/undecided (`reviewLogic.highConfidenceIds`) |
| Decision authorize (manual vs automatic matrix, allowlist, stale evidence, fixture refuse, output materialization) | Rust | `matching_authorize_join_save` / `_basic_save` → `authorize_decisions_against_evidence` → `accept_draft_decision` (`validate.rs`). Outputs are Host-materialized; client-supplied outputs are not trusted |
| Merge classify (add / already / replace / needs-replace / stale / conflict) | Rust | `plan_bulk_confirm` / `classify_merge` (`merge.rs`); `finish_join_authorization` |
| Live re-verification | Rust | `matching_verify_join_candidates` / `matching_verify_join_tuples` |
| Blank/NULL tuple, aligned/unique destination, replacement policy, atomic Mapping+Apply | Rust | `mapping_tuple_plan::{tuple_mapping_block, confirm_tuple_mapping, plan_batch_tuple_mapping}` (consumes `MatchingMergeItem`s — no second replacement policy) |
| Write policy (demo/import write-back) | Rust | `gate_commit_write_policy`, `DemoEvidenceRefused` |
| Dataset evaluate / decide / checkpoint / publish | Rust | `matching_dataset`, `matching_progress`, `matching_publication` |

TS retains: request construction + reply correlation (`authorization.ts`), session ledger/UI state, advisory draft gating, producer prompts, LLM transport.

**Not fully clean (honest):** 4 non-authorizing residual VIOLATIONS remain (F-04…F-07) plus the explicitly deferred Dataset items (F-08/F-09). None can cause a durable write Rust would refuse, but they let TS *display* suggestion state/metrics that Rust did not compute. They are listed with required actions; none was silently accepted.

---

## 2. Findings

| ID | Location | What it does | Owner | Action |
|----|----------|--------------|-------|--------|
| **F-01** | `matching/runTrial.ts` `applyProposalEnrichment` | Was: if Host allowlist non-empty and no proposed candidate → set `proposedCandidateId = allowlist[0]`; if state `no_candidates` → `proposed`. | **VIOLATION → FIXED** | **Removed** both promotions. Rust `retrieve.rs` explicitly forces *empty hard region ⇒ ambiguous, no auto-pick*; TS was inventing a proposal for that case. Allowlist now only unions into alternatives (lossless Host shortlist). Regression test added (`runTrial.test.ts`). |
| **F-02** | `lib/joinLensBatch.ts` `acceptHighConfidenceTupleBatch` | TS auto-accept: selects a target and marks a decision `accepted` from fuzzy scores. No production caller (tests only). | **VIOLATION (dead) → DELETED** | Deleted function + its test uses. Rust owns automatic eligibility. |
| **F-03** | `lib/joinLensBatch.ts` `collectTupleBatch` | TS collected "accepted" queue rows into `LensTupleMapping[]` (decision materialization). No production caller (tests only); live path is `matching_authorize_*` → Host-materialized rows. | **VIOLATION (dead) → DELETED** | Deleted function + test uses. |
| **F-04** | `lib/joinLensBatch.ts` `tupleBatchHighConfidenceTarget` + `matching/basic.ts` `adaptBasicReport` (`safe` → `proposed` vs `ambiguous` vs `below_threshold` vs `incomplete_search` vs `no_candidates`; per-proposal `coverage` counts) | TS classifies Basic suggestion state and coverage from the fuzzy `JoinTupleReport`. Mirrors Rust `key_match` / `advanced_auto_eligible` (0.88 / 0.03). | **VIOLATION (residual, non-authorizing)** | Documented in code (advisory). **Required:** Basic retrieval (`join_key_fuzzy_suggest`) returns Host-classified proposal state/coverage (reusing the logic behind `matching_basic_auto_eligible`; wire shape to be designed), then delete `tupleBatchHighConfidenceTarget` and state derivation in `adaptBasicReport`. Not done here: changes Basic review semantics (X-019 / Phase 1b follow-on). Host still re-derives eligibility at confirm/authorize/auto-eligible. |
| **F-05** | `App.tsx` → `matchingAutoEligible` / `matchingBasicAutoEligible` args; `joinLensBatch.ts` `BATCH_HIGH_CONFIDENCE_SCORE`, `BATCH_AMBIGUITY_GAP` | TS owns threshold constants and sends them as Host args. Rust has the same constants and `serde(default)`. | **VIOLATION (residual, policy constant)** | **Required:** mark `score_cutoff` / `gap_threshold` `#[ts(optional)]` in Rust, regenerate contracts, stop sending from App, drop TS constants once F-04 closes. Not done: needs contracts regeneration (Rust export bin) and coordinated Basic change. |
| **F-06** | `matching/semanticExpand.ts` `applyAllowlistToProposals` | After LLM alias expand: `no_candidates`/`incomplete_search` → `ambiguous`; sets `searchIncomplete=false` when candidates added. | **VIOLATION (residual, non-authorizing)** | **Required:** `matching_register_run_candidates` returns updated proposal projections (state / `searchIncomplete` / alternatives) from the Host snapshot; TS installs verbatim. Today Host only appends alternatives; its stored `search_incomplete` is unchanged, so TS view and Host cache can drift (Host automatic gate still uses Host values — no write bypass). |
| **F-07** | `matching/reviewLogic.ts` `deriveMatchingReview` (stale detection), `applyDraftChanges`, `previewBulkConfirm`, `previewReviewedConfirm` (gates: alternative-inclusion, `confirmTupleMapping`, duplicate/conflict keys, bulk-excluded states) | Draft-time gates mirror Rust `accept_draft_decision` (allowlist, stale evidence), `tuple_mapping_block`/`confirm_tuple_mapping`, `detect_proposal_conflicts`. TS computes `stale` by comparing decision run/evidence/semantic revision to proposal. | **Presentation (draft validity) with duplicated rules** | **RETAINED, advisory.** Draft validity ≠ durable validity (ADR-0056): final decision is `matching_authorize_*` + `plan_batch_tuple_mapping`. Duplicates (`tupleMappingBlock` / `confirmTupleMapping` in `joinLensTuple.ts` / `joinLensConfirm.ts` vs Rust `tuple_mapping_block`) cannot be deleted without a Host pre-check RPC or the UI would offer actions Host then refuses. **Required (optional follow-on):** expose Host `matching_review_preflight` (blank/NULL, conflict, stale) per proposal id and delete mirrors. |
| **F-08** | `matching/saveDatasetMapping.ts` `checkNotReplacing`, `buildSeedDraft`, `buildSourceDelta`, `loadApprovedPairs` | Dataset Save: TS overwrite policy ("refuse populated value") and Mapping/delta construction for the renderer-seed path. | **VIOLATION (deferred, documented in 1b)** | **Required:** route Dataset Save through `classify_merge` + `merge_items_to_dirty_delta` (`matching_plan_commit`). Explicitly deferred in invariant audit item 3; not changed here (separate overwrite semantics: "refuse populated" vs `NeedsExplicitReplace`). Durable write still goes through Host KeyMap persist (Phase 1a validators). |
| **F-09** | `matching/setEvaluation.ts`, `sessionEvaluation.ts`, `estimateSampling.ts` | Acquired-set evaluation (outcome buckets, coverage invariants, sampling projection). | **VIOLATION (deferred, Phase 2)** — read-only, no write/authorization | Deferred acquired-eval migration (invariant audit item 2). Pure projections; throw on inconsistent totals; never authorize. |
| F-10 | `matching/authorization.ts` | Builds authorize request; checks reply identity (`sessionId/runId/evidenceRevision`, exact materialized tuples) and verify-vs-authorize equality. | **Orchestration** | Retain. Defensive correlation; Host is authoritative. |
| F-11 | `matching/advanced.ts` (`runAdvancedMatching`, `lookupAdvancedMatching`, `commitAdvancedMatching`, `collectAdvancedDecisions`, `invalidate*`, `reconcile*`, `acknowledge*`) | Sequencing acquire → auto-eligible → authorize → verify → Apply → receipt ack; local-definition invalidation. `collectAdvancedDecisions` pre-checks arity/scope before Host. | **Orchestration** (+ advisory pre-check) | Retain. Scope/arity pre-checks are redundant with Host and could be dropped when preflight (F-07) exists. |
| F-12 | `matching/advanced.ts` `adaptAdvancedSnapshot` (`coverage.competitorsScored/Unknown/shortlistOmitted`, `searchIncomplete = !complete \|\| …`) | Display projection of Host snapshot; coverage counts derived locally. | **Presentation** (semantic-metric adjacent) | Retain; low risk. `!complete` branch is dead for successful acquire (Host refuses excess scope). Fold into F-04 follow-on (Host returns coverage). |
| F-13 | `matching/runTrial.ts` (`mapHostProposal`, `mapHostCandidate`, `installMatchingRetrieval`) | Maps Host retrieval to session views; UI install (selection/page/filter). | **Presentation/Orchestration** | Retain (post F-01). `state`/`provenance` default casts (`?? "proposed"`, `?? "fuzzy"`) are type-level fallbacks for contract optionality; no semantic source. |
| F-14 | `matching/basic.ts` (`collectBasicDecisions`, `matchingReceiptOwned`, `reconcileBasicContext`, `acknowledgeBasicReceipt`) | Local ledger → tuple list for Apply; LOCAL receipt ownership (X-020). | **Orchestration** | Retain. `collectBasicDecisions` output is cross-checked by `authorizationMatchesReview` against Host-materialized rows before Apply. |
| F-15 | `matching/llmRank.ts`, `semanticExpand.ts` (prompts, parse, `allowlistForProposal`, deterministic widen) | LLM transport + prompt construction; Host `validate_llm_intake` / `register_run_candidates` gate identities. No `cand:expand:*` fabrication (1b Slice 5). | **Orchestration** (external integration) | Retain. Deterministic allowlist widening (`widenAllowlistDeterministic`) only proposes target ids; Host registers or refuses. |
| F-16 | `matching/cascade.ts`, `relationships.ts`, `planDefaults.ts`, `attributeSuggestions.ts`, `executionPolicy.ts`, `types.ts` (`mapKeyToken`, `requireStringTuple`) | Tier labels, relationship index, plan defaults/suggestions, demo write refusal UX, view types. `mapKeyToken` is local indexing only (X-018). `matchingWriteRefusal` is a UX pre-gate; Host `DemoEvidenceRefused` / `gate_commit_write_policy` is final. | **Presentation** | Retain. `relationships.projectMatchingBaseline` now takes Host-resolved Join→Mapping binding (`mapping_tuple_plan` resolve). |
| F-17 | `matching/fixtures.ts` | Demo fixtures, `provenance: "fixture"` | **Presentation** | Retain. Never coerced; Host refuses. |
| F-18 | `packages/ui/src/app/matching/*.ts` | Two-line re-export shims to Application (ADR-0055). | — | Retain (layout). No logic. |
| F-19 | `components/FindRightDialog.tsx` L123/143, `matching/MatchingSetView.tsx` L65 | Filters/counts candidates by Host-provided `score_cutoff`/`scoreCutoff`. | **Presentation** | Retain; uses Host-provided cutoff, no new threshold. |
| F-20 | `components/matching/RelationshipInspector.tsx`, `FindRightDialog.tsx` (`tupleMappingBlock` button disable/messages) | Disable action + message for blank/NULL tuples. | **Presentation** (advisory mirror, see F-07) | Retain; Host `tuple_mapping_block` is final (Suggest Right and Matching both end at `plan_*_tuple_mapping`). |
| F-21 | `lib/bridge.ts` `matchingPlanCommit` | Typed wrapper for `matching_plan_commit`; no production caller (JOIN Save uses authorize + Apply; Dataset Save uses F-08 path). | **Dead wrapper** | Not deleted: Rust command + generated types are the intended F-08 target. Documented here to avoid accidental "dead code" removal. |
| F-22 | `lib/joinLensBatch.ts` `chooseBatchTarget`, `mergeTupleBatchLlm` | Legacy queue helpers; test-only callers after F-02/F-03. | Presentation helpers (no authorization) | Left in place (still referenced by prompt/LLM tests); candidates for later cleanup — not authority-bearing. |

---

## 3. Deleted / changed in this pass (Phase H)

| Change | Files |
|--------|-------|
| Removed fabricated proposed-candidate / state flip from Host-allowlist enrichment | `packages/application/src/matching/runTrial.ts`; regression in `runTrial.test.ts` |
| Deleted `acceptHighConfidenceTupleBatch`, `collectTupleBatch` (dead TS decision selection/collection) | `packages/application/src/lib/joinLensBatch.ts`; tests updated in `joinLensBatch.test.ts` |
| Labeled `tupleBatchHighConfidenceTarget` as advisory residual (F-04) | `joinLensBatch.ts` comment |

Not deleted (unsafe without behavior change): F-04/F-05/F-06/F-07 duplicates — each removal needs a Host-side replacement (see actions).

## 4. Verification run

- Application unit tests (bundled per `frontend/scripts/run-unit-tests.mjs` method): `lib/joinLensBatch`, `joinLensConfirm`, `joinLensTuple`, and every `matching/*.test.ts` — **pass**.
- `tsc --noEmit` for `@dwhforge/application` and `@dwhforge/ui` — **pass**.
- Rust crates not rebuilt (no Rust changed). Full `npm run test:unit`, component, Electron e2e, and live HostProcess matrix **not** re-run in this pass (the full unit run is slow/blocked by unrelated Host-process tests in this environment) — carried over as the open Phase 1b gap.

## 5. Unresolved VIOLATIONS (explicit)

| ID | Severity | Blocks write authority? | Next owner action |
|----|----------|-------------------------|-------------------|
| F-04 Basic state/coverage classification in TS | Medium | No (Host re-derives) | Host-classified Basic proposals; delete TS classifier |
| F-05 TS policy constants sent to Host | Low | No | `#[ts(optional)]` + regen; remove constants |
| F-06 TS state transition after LLM expand | Medium | No | Host returns updated proposal projections |
| F-07 Draft-gate mirrors of Rust rules | Low (advisory) | No | Optional Host preflight RPC |
| F-08 Dataset overwrite policy / delta build in TS | Medium | Partially (TS refuses *more*, Host KeyMap persist validates) | Route through `classify_merge` + dirty delta |
| F-09 Acquired-eval / sampling in TS | Low | No (read-only) | Phase 2 |
