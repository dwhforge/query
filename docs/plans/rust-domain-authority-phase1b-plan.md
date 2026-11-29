# Phase 1b plan — Matching domain authority

**Status:** Approved for implementation (architecture review corrections applied).  
**Baseline:** `10e6ce5f3ff1ef8f5b1b05cccb6cb775ae01ad37`  
**Implementation clarifications (mandatory):** evidence freshness ≠ cache membership; cache bounds by run count **and** memory; late results must not install into cancelled/closed/invalidated/superseded runs; persistence receipts bind exact decision set + mapping delta; in-flight Save edits stay independent drafts; Saved only after successful Phase 1a KeyMap persist.

Companion OpenSpec: [`openspec/changes/rust-domain-authority/`](../../openspec/changes/rust-domain-authority/).  
Handoff: [phase1-handoff](rust-domain-authority-phase1-handoff.md).


**Baseline:** `10e6ce5f3ff1ef8f5b1b05cccb6cb775ae01ad37`  
**Policy:** [ADR-0056](docs/adr/0056-rust-domain-authority.md), [ADR-0057](docs/adr/0057-canonical-domain-no-dual-representation.md)  
**OpenSpec:** [openspec/changes/rust-domain-authority/](openspec/changes/rust-domain-authority/)  
**Inventories:** [Rust Matching audit](695a7fdd-33d0-4c3e-8746-04d791c57bc7), [TS Matching audit](dcdbc53c-46ff-4b01-a6b2-029799d24ce7)

**Hard gate:** Architecture approved. Implement slices 0→7; do not begin Phase 1c/1d/2 without review.

**Architecture review (this revision):** Prior draft accepted in principle; eligibility, cache lifecycle, persistence boundary, LLM expansion, generated Views, and Dataset invariant classification corrected below. No broad redesign, new crates, legacy compatibility, speculative plugins, or Phase 1c/1d/2 work.

---

## Locked decisions

1. **Dead surfaces:** Verify production call graph, then eliminate unreachable algorithms — do not port/optimize them. Preserve supported Basic, Advanced, Dataset, and any remaining standalone Matching workflows.
2. **Eligibility split:** Automatic/bulk confirmation ≠ explicit manual confirmation. No blanket refuse of BelowThreshold or IncompleteSearch for manual confirm of a **valid, verified** candidate.
3. **Process-local Host run cache** for acquisition/retrieve evidence — not a stateful editor session; no disk-backed Matching session store; no new services.
4. **Commit planning ≠ durable persistence.** Host merge outcomes become Phase 1a KeyMap dirty-delta (or equivalent validated mutation input). Client live map snapshots are **not** warehouse SoT. `Saved` only after successful KeyMap persist.
5. **LLM ranking/expansion preserved.** Rank validates against Host registry; expansion registers new targets only via Rust-authoritative path. No TS/LLM-minted materializable outputs. No new AI/retrieval infrastructure.
6. **Dataset:** No scorer unification / acquired-eval refactor in 1b; **must** publish invariant ownership matrix (Rust vs deferred) — do not claim complete Matching authority while TS still owns unclassified domain rules.
7. **Contracts:** Generated observational + materializable types; TS composes presentation/editor state only. No handwritten parallel domain IR.

---

## 1. Dead-code elimination (accepted)

**Verify before delete** (grep + Desktop/CLI Matching Save paths):

| Surface | Current evidence | Action after verify |
|---------|------------------|---------------------|
| [`commitSave.ts`](packages/application/src/matching/commitSave.ts) / [`persistSave.ts`](packages/application/src/matching/persistSave.ts) | JOIN Save uses Basic/Advanced; App fallback only when `!joinBinding` | Eliminate if no live standalone producer remains; if a supported standalone workflow still needs Save, keep **orchestration** but not the O(D×B) accept loop — wire to Host commit-plan instead |
| Live `runMatchingTrial` | UI uses fixture trial; `LIVE_TRIAL_UNAVAILABLE` | Eliminate unreachable live branch only |
| Dead joinLens helpers / legacy confirm half / unused prompts | No non-test callers | Eliminate |
| `fullJoinContext` → Dataset props | Conflicting joinBinding gates | Fix wiring or remove unreachable props without breaking Dataset |

**Do not** optimize or Rust-port dead algorithms. **Preserve** Basic, Advanced, Dataset, Suggest Right / Lens interactive review.

---

## 2. Confirmation eligibility — operation matrix

Distinguish three layers:

| Layer | Meaning |
|-------|---------|
| **A. Candidate validity** | Identity present; materializable string outputs; hard constraints satisfied; not Fixture/demo; evidence not Stale; session/run binding consistent |
| **B. Automatic / bulk confirmation** | High-confidence / reviewed-bulk / unambiguous-batch claims — requires complete-enough search and threshold/gap policy for that producer |
| **C. Explicit manual confirmation** | User chose a specific candidate (ConfirmProposed / ChooseAlternative / manual lookup pick) |

### ConfirmProposed / ChooseAlternative (manual)

| Condition | Result |
|-----------|--------|
| Fixture / demo evidence | **Refuse** |
| Stale proposal/run/evidence | **Refuse** |
| Invalid / null materializable outputs; arity mismatch | **Refuse** |
| Hard constraint violation on selected pair | **Refuse** |
| Candidate not in proposal allowlist (or Host-registered lookup for that key) | **Refuse** |
| `NoCandidates` and no selected candidate | **Refuse** — obtain a candidate first |
| `BelowThreshold` / `Ambiguous` but selected candidate **valid (A)** | **Allow** |
| `search_incomplete` / `IncompleteSearch` but selected candidate **independently verified (A)** (in allowlist or Host lookup/re-verify of that identity) | **Allow** |
| `Rejected` / `Saved` (already durable) | **Refuse** rematerialize as new confirm without new evidence |

### Automatic / bulk confirmation (high-confidence, mass confirm)

| Condition | Result |
|-----------|--------|
| `search_incomplete` / `IncompleteSearch` | **Refuse** — incomplete search must not support automatic confidence claims |
| `BelowThreshold` / insufficient gap / producer threshold fail | **Refuse** automatic inclusion |
| `NoCandidates` | **Refuse** |
| Otherwise same **(A)** validity as manual | Required |

Interactive review, filter/page, manual lookup, defer/reject, and undo of **draft** bulk tokens remain TS presentation; Host is SoT for whether a confirm operation is auto-eligible vs manually eligible (structured refuse codes).

**Deferred ledger states** (`ConfirmedInDraft`, `Deferred`) stay draft UX; Host re-validates on commit-plan.

---

## 3. Host run cache (accepted + constraints)

**Purpose:** Hold acquisition + retrieve (+ scored shortlist) for a Host-minted run so verify/lookup/commit-plan do not resend full snapshots. **Not** an editor session: drafts, selection, pageIndex, chat remain TS.

### Ownership and identity

| Token | Establishes | Does **not** establish |
|-------|-------------|------------------------|
| `semantic_revision` | Plan comparison/key/identity/outputs/normalization semantics | Unchanged warehouse/source row bodies |
| `run_id` | One Host-minted evaluation episode bound to session + plan semantic revision + acquire fingerprint | Immutable external data forever |
| `evidence_revision` | Monotonic Host counter/token for this run’s cached evidence generation | Proof that remote tables are unchanged since acquire |

Plan/workspace fingerprint ≠ unchanged source data (ADR-0056).

### Lifecycle

| Event | Behavior |
|-------|----------|
| Acquire/retrieve success | Host mints `run_id` + `evidence_revision`; inserts cache entry keyed by `(project_uid or project_file identity, matching_session_id, run_id)` |
| Matching tab close / session discard | Evict that session’s runs |
| Project close / replace / Host drop project context | Evict all runs for that project |
| Plan `semantic_revision` change | Invalidate runs for that session (require re-acquire) |
| Cancel in-flight acquire | No cache insert; partial work discarded |
| Host process restart | Cache empty; clients get structured `run_missing` / `run_stale` and must re-run |
| Re-evaluate (user Refresh) | New `run_id` (or bump `evidence_revision` with replace); prior run evicted or marked superseded |
| Multiple Matching tabs | Separate `matching_session_id`s; independent cache entries; no cross-talk |

### Bounds

- Cap concurrent cached runs **and** aggregate memory consumption (exact caps from baseline RSS at implement time).
- Evict LRU / oldest superseded runs when either cap is exceeded.
- **Late results must not install** into cancelled, closed, invalidated, or superseded runs (generation / install-generation token on acquire).
- No disk-backed Matching session infrastructure in 1b.
- Measure: baseline verify payload bytes **and** cache RSS at Trial/Mass sizes before/after.

### Stale / missing run API

Structured errors: `run_missing`, `run_stale`, `run_superseded`, `project_mismatch` — UI re-acquires; no silent empty success.

---

## 4. Evidence freshness and commit-time verification

Cached acquisition membership is **not** proof of current source-data existence or unchanged target values. A workspace or plan fingerprint alone is insufficient.

Commit-time verification must distinguish:

1. Cached run membership and evidence identity (`run_id` / `evidence_revision`).
2. **Current** source-key existence (targeted re-read of affected keys unless a reliable data-snapshot/revision guarantee exists — none today).
3. **Current** target identity and materializable outputs.
4. **Current** hard-constraint satisfaction.
5. Mapping persistence concurrency (Phase 1a baseline/hash inside PG TX).

**Automatic confirmation** requires stronger evidence than explicit manual confirmation, including validity of applicable confidence and competitor assumptions (completeness, threshold/gap) **plus** targeted freshness checks on included keys.

**Manual confirm:** Requires candidate validity **(A)** plus targeted re-verification of the selected source key, target identity/outputs, and hard constraints — avoid full Matching recomputation. Cache miss/stale → `run_missing`/`run_stale` (re-acquire), not silent full recompute inside commit.

---

## 5. Commit plan vs persistence (Phase 1a reuse)

```mermaid
sequenceDiagram
  participant UI
  participant Host
  participant KM as KeyMapWrite_Phase1a
  UI->>Host: commit_plan(runId, decisions, explicitReplaceKeys)
  Host->>Host: eligibility + classify_merge
  Host-->>UI: MatchingMergeItem[] upserts_as_dirty_delta blockedReason
  alt ok
    UI->>KM: write_key_map_with_delta Phase1a
    KM-->>UI: content_hash / result
    UI->>UI: mark proposals Saved only on success
  else blocked or persist fail
    UI->>UI: retain ConfirmedInDraft / show conflict no Saved
  end
```

| Rule | Detail |
|------|--------|
| Commit-plan | Stateless w.r.t. Mapping file; uses Host cache + **Host-read or Host-validated** map baseline/live where needed — **not** trusting client-only live snapshots as warehouse truth |
| Persist | Existing Phase 1a `write_key_map` / dirty-delta / in-TX optimistic concurrency |
| Upserts | Host emits validated dirty-delta inputs (from_parts/output_values from **registered candidate outputs**); TS must not reinterpret merge outcomes or rebuild authoritative upserts |
| Persistence receipt | Bind outcomes to the **exact** captured decision set and mapping delta submitted for Save |
| In-flight edits | Edits while Save is in flight remain **independent drafts**; must not be silently folded into the in-flight receipt |
| `Saved` | Only successfully persisted decisions become Saved |
| Partial failure | Persist fails → no Saved; draft confirms retained; retry allowed |

Reuse Phase 1a concurrency and mutation semantics unchanged.
| Conflict / NeedsExplicitReplace | Commit-plan `ok=false` or items flagged; user sets `explicitReplaceKeys`; re-plan; then persist |
| All-or-none Save set | Preserve refuse-partial-Save for the planned upsert set unless product already documents otherwise — default: blockedReason stops persist |

---

## 6. LLM integration

| Capability | 1b rule |
|------------|---------|
| Ranking / reorder | Preserve; intake validated against **Host registry** for that run |
| Expansion / alias widen | Preserve UX; **new target identities** enter registry only via Rust command (e.g. register_lookup_candidate / expand_register) that verifies identity+outputs from Host acquisition/lookup SQL — **no** `cand:expand:*` TS fabrication of materializable values |
| Outputs | Always from Host-verified target row outputs |
| Out of scope | New providers, embeddings, local inference, semantic retrieval indexes |

---

## 7. Dataset Matching — invariant audit (required deliverable, limited scope)

Publish in plan docs / OpenSpec a table covering **common** invariants:

| Invariant | Basic | Advanced | Dataset | 1b status |
|-----------|-------|----------|---------|-----------|
| Hard constraints / null identity refuse | … | … | … | Fill from code: Rust vs TS |
| Decision eligibility / review actions | … | … | DuckDB-held decide | Dataset already Rust-held for decide |
| Merge / blank overwrite / explicit replace | classify_merge | JOIN path gaps | checkNotReplacing diverge | JOIN → Host merge in 1b; Dataset align or **deferred** with explicit note |
| Demo/fixture write refuse | … | … | … | Host |
| Finish-review / checkpoint | n/a | n/a | Rust checkpoint | Already Rust |
| Scorer / threshold policy | key_match | retrieve field_score | SQL jaro | **Deferred** unify |
| Acquired-eval / setEvaluation | n/a | n/a | TS | **Deferred** Phase 2 |
| Publication | n/a | n/a | Rust publish | Already Rust |

**Claim discipline:** Phase 1b claims authority over Basic/Advanced confirm eligibility, run cache, JOIN commit-plan→KeyMap delta, LLM registry registration, and listed dead-code removal — **not** “complete Matching domain authority” while Dataset overwrite/scorer/acquired-eval remain deferred.

---

## 8. Generated domain models

Nullable observations ≠ license for parallel IR.

| Need | Approach |
|------|----------|
| Materializable candidate/proposal/decision/merge | Existing generated contracts; extend with `#[ts]` as needed |
| Observational scores, nullable display fields, evidence notes | **Generate** observational DTOs from Rust (e.g. `MatchingCandidateObservation` with `Option` fields) **or** compose `MatchingCandidate` + small generated `MatchingScoreEdge` / note types |
| Tab shell (pageIndex, selection, chatCollapsed, local draft tokens) | TS-only presentation — **not** domain duplicates |
| Retained `*View` aliases | Each remaining View must be listed in the 1b doc with: composed generated parts + UI-only fields; **ELIMINATE** Host-shaped duplicates (`state`, `provenance`, string mapKey clones, etc.) |

No legacy `from`/`to` or dual confirmation vocabularies.

---

## 9. Implementation sequence

### Slice 0 — Docs / OpenSpec
Land corrected plan under `docs/plans/`, update tasks/design/handoff; eligibility matrix + cache lifecycle + Dataset invariant stub table.

### Slice 1 — Dead-code elimination
Call-graph proof; delete unreachable; preserve workflows; fix App Save routing accordingly.

### Slice 2 — Eligibility matrix in Rust
Auto vs manual operation codes; tests for manual below-threshold, manual incomplete+verified candidate, auto refuse incomplete/below-threshold, NoCandidates, Fixture, Stale.

### Slice 3 — Run cache
Mint ids; lifecycle/bounds/errors; baseline payload + RSS; multi-tab; cancel; restart.

### Slice 4 — Commit-plan → Phase 1a dirty delta
Host merge items; explicit replace; persist orchestration; Saved after success; conflict/retry tests.

### Slice 5 — LLM registry path + generated observational contracts
Register expansion; rank vs registry; shrink Views.

### Slice 6 — Dataset invariant audit document
Complete §7 table with file:fn citations; mark deferred explicitly.

### Slice 7 — Verification report
Extended matrix below + 10/100/1000 + Desktop/CLI + SHA.

---

## 10. Verification / acceptance

### Functional cases (required)

- Manual confirm below threshold (valid candidate).
- Manual confirm of verified candidate after incomplete search.
- Automatic/bulk refuse on incomplete search or insufficient evidence.
- Stale source/target / run_missing / run_stale.
- Commit-plan OK then persist conflict / failure → not Saved; retry.
- Explicit replacement consent path.
- Cache eviction, cancellation cleanup, repeated evaluate without unbounded RSS growth.
- Host restart → missing run → re-acquire.
- Existing LLM expansion via Host registration (no fabricated materializable values).
- Multiple active Matching tabs (isolated runs).
- Fixture/demo refuse.
- Basic + Advanced + Dataset regressions for **supported** workflows.

### Performance

- Actual baseline vs final: RPC count, request/response bytes, wall latency, cache RSS for representative 10 / 100 / 1000 decision workflows (Basic and Advanced as applicable).
- Desktop Matching e2e + CLI + Host tests.
- Exact tested SHA + environmental limits in completion report.

### Exit criteria

- Corrected plan items implemented; OpenSpec 1b tasks checked.
- No claim of full Matching domain authority beyond §7.
- No Phase 1c/1d/2, no new crates/services, no semantic retrieval stack.
