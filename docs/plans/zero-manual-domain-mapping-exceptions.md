# Zero Manual Domain Mapping — Exception / decision register

Every remaining domain mapper is a **potential architectural ownership violation** until analyzed.  
Audit companion: [zero-manual-domain-mapping-audit.md](zero-manual-domain-mapping-audit.md).

**Legend:** ELIMINATE | GENERATE | MOVE DOMAIN OPERATION TO RUST | RETAIN WITH JUSTIFICATION

---

## Mapper / duplicate register

### X-001 — Application Project IR (`pipeline.ts`)

| Field | Content |
|-------|---------|
| Location | `packages/application/src/models/pipeline.ts` (interfaces: Project, Workspace, QueryDef, TransformationStep, KeyMapDef, …) |
| Source | Handwritten TypeScript draft IR (Application) |
| Target | Intended: `@dwhforge/contracts` (Rust SoT) |
| Semantic difference | Draft optionality vs wire requiredness (storage, from_column, path_kind, execution_engine, …); extra `QueryDef.source_id`; PreviewResult TS-only |
| Generation limitation | None for durable IR — already generated. Draft incompleteness ≠ need for a second full hierarchy |
| Domain ownership | Durable IR, defaults, migration → **Rust**. Editor incompleteness → UI form Partial or generated draft DTO |
| Alternative | Wire-as-document; `Partial<>` / omit-helpers for incomplete forms; optional Rust `Draft*` only if Host accepts drafts |
| Runtime cost | Today: recursive `toWire*` copy on save/preview. After: identity or leaf defaults |
| Recommendation | **ELIMINATE** parallel interfaces |
| Acceptance | Application compiles on contracts; no field dual-maintenance; fixtures green |
| Z1 status | **CLOSED** — `pipeline.ts` re-exports `@dwhforge/contracts` |

### X-002 — `toWire.ts` conversion module

| Field | Content |
|-------|---------|
| Location | `packages/application/src/wire/toWire.ts` (`toWireProject`, `toWireKeyMapDef`, `toWireTransformationStep`, `saveProjectArgs`, `keyMapWhArgs`, …) |
| Source | Application draft models |
| Target | Generated contracts / SaveProjectArgs / KeyMapWhArgs |
| Semantic difference | Exists only because of X-001 optionality drift + duplicated serde defaults |
| Generation limitation | N/A — mapping is not a generator limit |
| Domain ownership | Default fills (`seed`, `"from"`, `path_kind`, migrate) are **domain/serde** → Rust inbound |
| Alternative | Remove module after Wire-as-document; Host serde defaults absorb missing fields |
| Runtime cost | Full-tree allocation/copy per save/preview today |
| Recommendation | **ELIMINATE** (do not assume retention) |
| Acceptance | Module deleted; callers pass contract-typed values; behavior parity tests |
| Z1 status | **CLOSED** — module deleted |

### X-003 — `dirtyDelta.ts` parallel types

| Field | Content |
|-------|---------|
| Location | `packages/application/src/mappings/dirtyDelta.ts` |
| Source | Application (required `deletedFroms`, baseline `existed`/`to`) |
| Target | `contracts/KeyMapDirtyDelta` / `KeyMapDirtyBaseline` (more optional) |
| Semantic difference | Requiredness only — same camelCase wire names |
| Generation limitation | None |
| Domain ownership | Wire shape → Rust. Editor “must send deletes list” is form invariant, not a second type |
| Alternative | Use contracts; enforce non-empty deletes in editor logic if needed |
| Runtime cost | Trivial today (`toWireKeyMapDirtyDelta`) |
| Recommendation | **ELIMINATE** |
| Acceptance | Single type; KeyMap WH args typecheck |
| Z1 status | **CLOSED** — re-export contracts |

### X-004 — Application + UI `pgImport` type copies

| Field | Content |
|-------|---------|
| Location | `packages/application/src/models/pgImport.ts`; `packages/ui/src/lib/pgImport.ts` |
| Source | Was handwritten TS; **Z2 CLOSED** for plan/scan/commit/diagnose types |
| Target | Generated contracts (`PgImportPlan`, `PgImportScan*`, `PgImportCommitArgs`, `PgImportOutcome`, …) |
| Semantic difference | None for wire shapes — Application/UI re-export contracts |
| Generation limitation | Closed (TS derive + export_ts / export_ts_host) |
| Domain ownership | Registry + write-back refusal → **Rust**. UI messaging only |
| Alternative | **GENERATE** plan/scan/commit DTOs; **ELIMINATE** TS duplicates; **MOVE** refusal to Host |
| Runtime cost | Duplicate maintenance eliminated for wire types |
| Recommendation | **GENERATE** + **ELIMINATE** duplicates + **MOVE** refusal |
| Acceptance | Single generated types; Host refuses illegal writes without UI |
| Z2 status | **CLOSED** for GENERATE/ELIMINATE wire duplicates (incl. bridge args + ScanHit∘Snapshot flatten). Residual: `importWriteRefusal` / `writeBackBlock` messaging (see X-009) |

### X-005 — Matching / fuzzy / dataset Host types

| Field | Content |
|-------|---------|
| Location | `packages/application/src/matching/hostTypes.ts`; bridge Matching RPC surfaces |
| Source | Handwritten TS ≈ Rust structs/`Value` |
| Target | Generated Host/engine DTOs |
| Semantic difference | Intended isomorphic |
| Domain ownership | Matching wire → **Rust** |
| Recommendation | **GENERATE** |
| Acceptance | Contracts freshness; TS imports generated types; hostTypes/bridge are re-exports |
| Z3 status | **CLOSED (wire GENERATE)** — caps, plan/retrieve, fuzzy/JoinTuple, Advanced acquire/verify/lookup, Dataset matching + progress/publication, draft accept / plan commit / LLM intake, retrieve request. Residuals for session Views → X-016+ |

### X-006 — Join diagnostics / prepare / explain

| Field | Content |
|-------|---------|
| Location | `packages/application/src/diagnostics/joinHost.ts`; bridge explain/near-miss |
| Source | Handwritten TS |
| Target | Generated engine DTOs |
| Semantic difference | Intended isomorphic |
| Domain ownership | Execution/metrics DTOs → **Rust** |
| Recommendation | **GENERATE** |
| Acceptance | Generated types used by Application + UI |
| Z3 status | **CLOSED** — prepare/status/progress + JoinDiagnostics + Explain/NearMiss/Blame/`JoinKeySide`/`JoinKeyTuple` generated; bridge re-exports |

### X-016 — Matching session View models vs Host contracts

| Field | Content |
|-------|---------|
| Location | `packages/application/src/matching/types.ts` (`*View`, nested `MatchingRunMetrics`, `MatchingFinalDiffRow`, evidence notes/edges) |
| Source | Session/review projection |
| Target | Generated `MatchingCandidate` / `MatchingProposal` / `MatchingDecision` / flat `MatchingRunMetrics` / merge items |
| Semantic difference | Views embed Host-equivalent identity **plus** nullable tuples, display fields, bulk origin, nested caps. `fixture` provenance is demo-only (Host omits). FinalDiff vocabulary ≠ `MatchingMergeOutcome` |
| Domain ownership | Host-shaped fields → contracts. Filter/paging/selection/evidence note strings → TS |
| Recommendation | **ELIMINATE** parallel Host-shaped fields over time; **RETAIN** pure UI; **MOVE** FinalDiff authority onto Host merge items (Phase 1b) |
| Acceptance | No second ProposalState; commit uses `requireStringTuple` + generated Args; fixture never silent-weakens domain |
| Phase E audit status | **PARTIAL** — Host-shaped identity/revision fields are contract types; remaining View-only derivations are tracked as X-034 / X-036 / X-037 (see [final audit](rust-domain-authority-matching-final-audit.md)). FinalDiff / merge outcome now Host-authored (`MatchingAuthorizeJoinSaveResult.finalDiff`, `mergeItems`) |

### X-017 — Fixture provenance boundary

| Field | Content |
|-------|---------|
| Location | `MatchingProvenance::Fixture` (Rust + contracts); `fixtures.ts`; `accept_draft_decision` → `DemoEvidenceRefused`; `commitMatchingSession` demo session gate |
| Semantic difference | Fixture is explicit domain provenance; never coerced to `manual`. Materialization refused in Rust regardless of `writeAllowed` |
| Recommendation | **GENERATE** (done — Fixture enum). Host remains sole durable write gate |
| Acceptance | No silent `fixture→manual`; Host refuses fixture materialization; demo session cannot call plan commit successfully |

### X-018 — `mapKeyToken` dual algorithm

| Field | Content |
|-------|---------|
| Location | TS `JSON.stringify`; Rust `parts.join("\0")` |
| Recommendation | **RETAIN** client-local indexing only; never send TS tokens as Host keys |
| Acceptance | Wire always sends `string[]`; Host re-tokens |

### X-019 — Advanced/Basic projection transforms (reclassified)

| Field | Content |
|-------|---------|
| Location | `advanced.ts` (`adaptAdvancedSnapshot`, `buildEnrichment`), `runTrial.ts` (`installMatchingRetrieval`, proposal/candidate mapping) |
| Classification | **Not exclusively orchestration.** Split: |
| | **UI/session installation** — clear decisions, selectedProposalId, pageIndex, chatCollapsed, evidence note strings → **RETAIN** TS |
| | **Candidate eligibility** — proposed-first alternative inclusion, allowlist composition from Host shortlist → evaluate **MOVE** to Rust (Phase 1b) |
| | **Proposal state transitions** — searchIncomplete OR with acquisition.complete; suggestion vs ledger state → **MOVE** authoritative transitions to Rust |
| | **Search completeness** — `!complete` / truncation flags → Host acquisition fields already exist; stop reinventing in adapt |
| | **Coverage / evidence metrics** — competitorsScored/Unknown, shortlistOmitted rebuilt in TS → **MOVE** or expose from Host retrieve/acquisition |
| | **Run / revision binding** — runId/evidenceRevision stamping, binding asserts → Host validates; TS may re-assert defensively until 1b |
| Recommendation | **MOVE** domain slices above into Rust Phase **1b** (not mere RPC batching). **RETAIN** pure presentation. `planToWire` clones already eliminated |
| Acceptance | Phase 1b plan lists each domain slice; adapt/enrichment shrink to UI install after Host returns review-ready projections |
| Phase E audit status | **PARTIAL** ([final audit](rust-domain-authority-matching-final-audit.md)). **Closed:** candidate eligibility / auto eligibility / manual-vs-automatic matrix / merge classify / outputs materialization → Rust (`matching_authorize_*`, `matching_*auto_eligible`); TS-fabricated `proposedCandidateId` and `no_candidates → proposed` removed from `applyProposalEnrichment` (F-01); dead TS auto-accept/collect (`acceptHighConfidenceTupleBatch`, `collectTupleBatch`) deleted (F-02/F-03). **Residual (non-authorizing; Host re-derives):** Basic suggestion-state + coverage classification in `adaptBasicReport`/`tupleBatchHighConfidenceTarget` (F-04, → X-034); TS policy constants sent to Host (F-05, → X-035); post-LLM-expand state/`searchIncomplete` transition in `applyAllowlistToProposals` (F-06, → X-036); Advanced `coverage` counts + `searchIncomplete = !complete \|\| …` display projection (F-12) |

### X-034 — Basic suggestion-state classification in TS

| Field | Content |
|-------|---------|
| Location | `packages/application/src/matching/basic.ts` `adaptBasicReport`; `packages/application/src/lib/joinLensBatch.ts` `tupleBatchHighConfidenceTarget`, `tupleBatchProposals` |
| Semantic difference | TS decides `proposed` / `ambiguous` / `below_threshold` / `incomplete_search` / `no_candidates` and per-source coverage from `JoinTupleReport`; Rust owns the same matrix (`key_match`, `advanced_auto_eligible_proposal_ids`, `matching_basic_auto_eligible`) |
| Domain ownership | **Rust** (matching decision eligibility, semantic metrics) |
| Recommendation | **MOVE DOMAIN OPERATION TO RUST** — Host returns classified Basic proposals + coverage; delete TS classifier |
| Status | **OPEN (VIOLATION, non-authorizing)** — marked advisory in code (F-04). Host authorize/auto-eligible never trust TS state |
| Acceptance | `tupleBatchHighConfidenceTarget` deleted; `adaptBasicReport` installs Host state verbatim |

### X-035 — Matching score/gap policy constants in TS

| Field | Content |
|-------|---------|
| Location | `joinLensBatch.ts` `BATCH_HIGH_CONFIDENCE_SCORE` (0.88) / `BATCH_AMBIGUITY_GAP` (0.03); `App.tsx` auto-eligible calls; generated `MatchingAutoEligibleArgs` / `MatchingBasicAutoEligibleArgs` (`scoreCutoff` / `gapThreshold` required) |
| Domain ownership | **Rust** (`MATCHING_HIGH_CONFIDENCE_SCORE`, `MATCHING_AMBIGUITY_GAP`, `default_score_cutoff`) |
| Recommendation | **GENERATE** — make args optional in Rust (`#[ts(optional)]`), regenerate contracts, stop sending; delete constants with X-034 |
| Status | **OPEN (low)** |

### X-036 — Post-LLM-expand proposal state transition in TS

| Field | Content |
|-------|---------|
| Location | `packages/application/src/matching/semanticExpand.ts` `applyAllowlistToProposals` (`no_candidates`/`incomplete_search → ambiguous`, `searchIncomplete=false`) |
| Semantic difference | Host `matching_register_run_candidates` appends alternatives only; Host-cached `state`/`search_incomplete` unchanged → TS view can drift from Host snapshot (Host automatic gate still correct) |
| Domain ownership | **Rust** (proposal state transitions) |
| Recommendation | **MOVE DOMAIN OPERATION TO RUST** — register result returns updated proposal projections |
| Status | **OPEN (VIOLATION, non-authorizing)** |

### X-037 — Draft-gate mirrors of Rust tuple/ledger rules

| Field | Content |
|-------|---------|
| Location | `joinLensTuple.ts` `tupleMappingBlock`, `joinLensConfirm.ts` `confirmTupleMapping` (callers: `reviewLogic`, `basic.ts`, `joinLensBatch.ts`, `FindRightDialog`, `RelationshipInspector`); `reviewLogic` `previewBulkConfirm` / `previewReviewedConfirm` / `deriveMatchingReview` stale + conflict gating |
| Semantic difference | Duplicates Rust `mapping_tuple_plan::{tuple_mapping_block, confirm_tuple_mapping}`, `detect_proposal_conflicts`, `accept_draft_decision` staleness for **draft** UX |
| Domain ownership | Durable validity → **Rust** (final at `matching_authorize_*` + `plan_batch_tuple_mapping`); draft validity → UI |
| Recommendation | **RETAIN WITH JUSTIFICATION** (advisory draft gating); optional later **MOVE** via Host preflight RPC |
| Status | **RETAINED** — not deletable without behavior change / new RPC. Must never be the sole gate (verified: Host refuses independently) |

### X-038 — Dataset Save overwrite policy / delta construction in TS

| Field | Content |
|-------|---------|
| Location | `packages/application/src/matching/saveDatasetMapping.ts` (`checkNotReplacing`, `buildSeedDraft`, `buildSourceDelta`, `loadApprovedPairs`) |
| Domain ownership | **Rust** (`classify_merge`, `merge_items_to_dirty_delta`, `matching_plan_commit`) |
| Recommendation | **MOVE DOMAIN OPERATION TO RUST** |
| Status | **OPEN / DEFERRED** (Phase 1b invariant audit item 3); durable write still passes Host KeyMap persist validation. `bridge.matchingPlanCommit` is the intended target (currently no production caller) |

### X-039 — Acquired-set evaluation / sampling in TS

| Field | Content |
|-------|---------|
| Location | `matching/setEvaluation.ts`, `sessionEvaluation.ts`, `estimateSampling.ts` |
| Domain ownership | Semantic metrics → **Rust** |
| Recommendation | **MOVE DOMAIN OPERATION TO RUST** (Phase 2) |
| Status | **OPEN / DEFERRED** — read-only, no write/authorization authority |

### X-020 — JOIN tuple commit receipt (handwritten)

| Field | Content |
|-------|---------|
| Location | `joinLensBatchCommit.ts` `TupleBatchCommitReceipt` |
| Recommendation | **RETAIN WITH JUSTIFICATION** (LOCAL ack; distinct from publication / plan-commit receipts) |
| Acceptance | Documented LOCAL-only; no conflation with `MatchingPublicationReceipt` |

### X-007 — PreviewResult / ColumnMetadata

| Field | Content |
|-------|---------|
| Location | `packages/application/src/models/pipeline.ts` |
| Source | Handwritten |
| Target | Host preview JSON |
| Semantic difference | Presentation-adjacent but structured Host result |
| Generation limitation | No Rust DTO exported |
| Domain ownership | Preview payload shape → **Rust** Host DTO |
| Alternative | **GENERATE** `PreviewResultDto` |
| Recommendation | **GENERATE** |
| Acceptance | Contracts; Desktop/CLI typechecked |
| Z3 status | **CLOSED** — `PreviewResult` + `ColumnMetadata` generated; `pipeline.ts` re-exports |

### X-008 — `migrateProject` / `emptyProject` defaults

| Field | Content |
|-------|---------|
| Location | `pipeline.ts` migrate/empty; mirrored in `toWireProject` |
| Source | TypeScript |
| Target | Document readiness for Host |
| Semantic difference | Overlaps Rust `prepare_project_document` (version gate only; no migration) / serde defaults |
| Generation limitation | N/A |
| Domain ownership | Format migration + durable defaults → **Rust** |
| Alternative | Load/save always via Host migration; TS only constructs UI empty shells calling Host or using Wire + minimal ids |
| Runtime cost | Dual migration drift |
| Recommendation | **MOVE DOMAIN OPERATION TO RUST** (authoritative); thin TS factory OK for empty ids if non-authoritative |
| Acceptance | Legacy load tests only on Rust path; TS migrate shrinks or deletes |
| Z1 status | **CLOSED** — `migrateProject` removed from Application/UI |

### X-009 — UI KeyMap / PG write gates

| Field | Content |
|-------|---------|
| Location | `packages/ui/src/lib/keyMapQuery.ts`, `pgImport.ts` (`importWriteRefusal`, `writeBackBlock`) |
| Source | TypeScript (comments claim mirror Rust) |
| Target | Host write paths |
| Semantic difference | Eligibility rules duplicated |
| Generation limitation | N/A |
| Domain ownership | **Rust** must enforce; TS may message |
| Alternative | Rely on Host errors; delete sole-authority UI checks |
| Recommendation | **MOVE DOMAIN OPERATION TO RUST** (+ demote UI) |
| Acceptance | CLI/raw RPC cannot bypass; UI tests expect Host refusal |
| Phase 1a status | **PARTIAL** — Host `source_write_import_refusal` requires registry on Source writes; `KeyMapDef::validate` + SCD live overlap under advisory lock on dirty-delta. UI `importWriteRefusal` / `validateKeyMapEntries` messaging/draft only. Residual: client still supplies registry (stateless Host); seed-name / SCD ms-vs-s draft parity (F5/F7) open |

### X-010 — Bridge preview without toWire

| Field | Content |
|-------|---------|
| Location | `packages/ui/src/lib/bridge.ts` preview/describe/join/fuzzy/matching (raw drafts) |
| Source | Application draft Project/Workspace |
| Target | Host |
| Semantic difference | hostOperations converts; bridge often does not → dual paths |
| Generation limitation | N/A |
| Domain ownership | Same wire as Host expects |
| Alternative | Single Application Host façade with contract types |
| Recommendation | **ELIMINATE** dual path |
| Acceptance | Desktop and CLI same typed construction |
| Z1 status | **CLOSED** — bridge uses Application `createHostOperations` for preview/describe/save |

### X-011 — MatchingTabSession / KeyMap editor session

| Field | Content |
|-------|---------|
| Location | `matching/types.ts`, `mappings/keyMap/types.ts` |
| Source | Application workflow **container** |
| Target | N/A (session shell) |
| Semantic difference | Session ledger ≠ Project document; embeds domain plans/decisions/candidates/revisions/outcomes/receipts |
| Generation limitation | N/A |
| Domain ownership | **Container/orchestration/presentation → TS.** Embedded domain plans, decisions, candidate identities, semantic revisions, outcomes, persistence receipts → **Rust-generated contracts**. Do not classify the whole session as TS-owned merely because it is a session. |
| Alternative | Session shell + compose generated contracts for domain embeds |
| Recommendation | **RETAIN WITH JUSTIFICATION** (session container only); domain embeds → contracts (GENERATE remaining Matching DTOs in Z3) |
| Acceptance | No parallel domain IR inside session fields |

### X-012 — Workbench / cancellation / layout / CLI publicProject

| Field | Content |
|-------|---------|
| Location | `ui/app/workbench/tabs.ts`, abortable, App layout, CLI `publicProject` |
| Source | TS presentation / orchestration |
| Target | User/agent UX |
| Semantic difference | Not domain SoT |
| Generation limitation | N/A |
| Domain ownership | TS/UI/CLI interface |
| Alternative | Keep; project summary may map from contracts without redefining IR |
| Recommendation | **RETAIN WITH JUSTIFICATION** |
| Acceptance | No domain defaults/validation owned here |

### X-013 — Transport envelope / Invoker erase

| Field | Content |
|-------|---------|
| Location | `hostRpc.ts` unpack; HostClient `invoke` |
| Source | ADR-0029 envelope / JSON |
| Target | Decoded payload |
| Semantic difference | Transport vs domain |
| Recommendation | **RETAIN WITH JUSTIFICATION** (adapter) |
| Acceptance | Domain `{ok,log}` not mistaken for envelope |

### X-014 — Identity allocation (`newQueryId`, UUID)

| Field | Content |
|-------|---------|
| Location | `pipeline.ts` `newId` / `emptyProject` crypto.randomUUID |
| Source | Client-proposed ids at interface |
| Target | Document / Query / Mapping ids |
| Semantic difference | Interface-local allocation vs durable domain identity semantics |
| Domain ownership | **Rust owns** Project UID, Query, Mapping, Matching Run identity **semantics**. Client-proposed identifiers permitted where the domain contract explicitly supports them. |
| Alternative | Keep client mint for supported ids; **no UUID-only RPC** |
| Recommendation | **RETAIN WITH JUSTIFICATION** (client-proposed where contract allows) — Z4 decision: no UUID-only RPC |
| Acceptance | ADR note; no separate UUID generation RPC |
| Z4 status | **CLOSED** (decision documented; helpers remain client mint) |

### X-015 — MappingCheck projection optional attrs

| Field | Content |
|-------|---------|
| Location | Rust `MappingCheckProjection::Attrs` `left_attrs` / `right_attrs` / `sample_columns` |
| Source | Wire may omit empty vecs (`skip_serializing_if`) |
| Target | TS optional arrays |
| Recommendation | **GENERATE** (annotation fix) |
| Acceptance | Fixture omit attrs; TS optional |
| Z4 status | **CLOSED** — `#[ts(as = "Option<Vec<String>>", optional)]` |

### X-021 — ObjectTarget custom Serde vs ts-rs

| Field | Content |
|-------|---------|
| Location | `dwh-pipeline` `ObjectTarget` + `#[ts(type = "string \| { scope: … }")]` |
| Semantic difference | Custom Serde (bare string local / object external) ≠ default tagged enum; hand-pinned TS type matches wire |
| Recommendation | **RETAIN WITH JUSTIFICATION** — natural Rust enum + custom Serde is the domain; pinned `#[ts(type=…)]` is required so generation matches wire. Do not add a parallel DTO |
| Acceptance | No second ObjectTarget mapper; contracts pin equals Serde |

### X-022 — Project session path vs document

| Field | Content |
|-------|---------|
| Location | Host `ProjectContext { project, rootPath }`; `Project` has no `root_path` |
| Semantic difference | Open-file path is session/IPC composition, never a document field |
| Recommendation | **ELIMINATE** field-on-Project + JSON reinjection; **RETAIN** Host-owned `ProjectContext` |
| Acceptance | Load/save return typed `ProjectContext`; Application/UI single path owner via ProjectController ports |
| Phase 1a status | **CLOSED** (ProjectContext commit) |

### X-023 — Soft-migrate helpers (`normalizeAttrsProjection`, `*Eff`)

| Field | Content |
|-------|---------|
| Location | `mappingCheck.ts`, `keyMap.ts` |
| Semantic difference | Mirrors Rust soft-migrate / effective-column helpers |
| Recommendation | **DOCUMENT** now; **ELIMINATE** after Host/document always returns normalized shapes (post–Phase 1a edge) |
| Acceptance | No dual IR; helpers shrink as Rust load guarantees stabilize |
| Phase 1a status | **PARTIAL (defaults only)** — dual soft-reads removed; `*Eff` are empty-default wrappers over canonical fields. Delete/rename when UI/Application call sites use `from_columns` / `from_parts` / `output_*` directly. Rust `valid_*_col_eff` are SCD column defaulting helpers (not dual IR) — rename optional. Draft `validateKeyMapEntries` removal conditions documented on the function + Phase 1a verification. |

### X-024 — `UntypedArgs` / `JsonValue` command types (typed Host client)

| Field | Content |
|-------|---------|
| Location | `packages/contracts/commands.ts` (generated): `UNTYPED_HOST_COMMAND_TYPES`; `packages/application/src/rpc/createInvoker.ts` `DynamicInvoker`; `packages/ui/src/lib/bridge.ts` (`hostOps.invokeDynamic`) |
| Semantic difference | Catalog request/response DTOs without a ts-rs type degrade to `UntypedArgs`(= `object`) / `JsonValue`(= `unknown`). Legacy UI bridge call sites still use `invoke<T>(string, object)` with UI-local `T`. |
| Recommendation | **GENERATE** — derive `#[ts]` DTOs for each listed command (JoinDiagArgs, PreviewArgs, AppSettingsDto, …), then delete the entry; remove `DynamicInvoker` when `bridge.ts` migrates. |
| Acceptance | `UNTYPED_HOST_COMMAND_TYPES` empty; no `invokeDynamic` callers. |

### X-025 — Untyped Host error message fallbacks (`hostRpc.ts`) — **CLOSED**

Every Host dispatch failure now carries a structured `HostError` (`error_detail.kind`); TypeScript classifies failures **only** by `errorDetail.kind`. Historical record follows.

| Field | Content |
|-------|---------|
| Former location | `packages/application/src/rpc/hostRpc.ts` `LEGACY_CANCELLED_MESSAGE`, `LEGACY_CONFLICT_MESSAGE` (deleted); message-text fallbacks in `App.tsx` and `MappingQualityOverview.tsx` (deleted) |
| Resolution | **ELIMINATED.** Rust `RpcError` (`backend/crates/dwh-host/src/error.rs`) is a single-form wrapper around `HostError` — the kind-less `Message` variant is gone and `rpc_error_reply` always emits `error_detail` (also for invalid-JSON / oversize / serialize frame errors). `From<String>`/`From<&str>` remain only as the engine-string boundary (`Result<_, String>` crates + `?`): `PREVIEW_CANCELLED_MESSAGE` → `Cancelled`, `refused:` / `concurrently` / `hash mismatch` → `Conflict`, everything else → `Internal` (message preserved; correlation id `untyped`). Handlers map known cases explicitly (missing args → `Validation`, missing resource → `NotFound`, stale live tuple evidence → `Conflict`, unknown command → `Unsupported`, lock/serde → `Internal`). Stale-revision transport = `Conflict` (no `StaleRevision` kind — documented in `error.rs`). |
| TypeScript | `isHostCancelled` = `kind === "cancelled"` or explicit client `AbortError`; `isHostConflict` = `kind === "conflict"`. No regex on Host message text. Transport disconnect/timeout stay Application-level errors (not Host kinds). |
| Acceptance (met) | Regexes deleted; `RpcError` cannot be constructed without a `HostError`; `NotFound` / `PermissionDenied` kinds exist; `hostRpc.test.ts` asserts kind-less errors are never cancelled/conflict. |
| Residual (not an exception) | Engine/pipeline `Result<_, String>` errors that reach the Host via `?` surface as `Internal` unless they match the Cancelled/Conflict signals above; promoting individual cases to `Validation` is incremental Rust-side work, with no TypeScript fallback. |

### X-026 — Synchronous TS authoring-graph consumers (`queries/graphDeps.ts`) — **CLOSED (deleted)**

Replaced by Host `graph_project` evidence + `graphEvidence.ts` revision-bound cache. Remaining sync readers throw on missing/stale evidence (no local walk fallback). Historical record of the retired exception follows.

| Field | Content |
|-------|---------|
| Location | `queryNavigation.ts` (Join input revision), `previewTransport.ts` (focus key-map closure), `mappingCheck.ts` (input revisions), `mappingCreate/service.ts` + `keyMap/applyPlan.ts` (basis fingerprints) |
| Semantic difference | Same edge extraction as Rust `graph_authoring`, reimplemented in TS for sync render/reducer call paths. Query Editing no longer uses it (Rust `query_edit`). |
| Recommendation | **MOVE DOMAIN OPERATION TO RUST** — consume `graph_project` evidence (`GraphProjection`) via an async/renderer-cache path, then delete `graphDeps.ts`. |
| Acceptance | `graphDeps.ts` deleted; no TS hashing of basis; Phase 1c deletion inventory complete. |

### X-027 — Phase D Mapping domain moved to Rust (`mapping_*` Host commands)

Domain algorithms deleted from TS (`tupleMapping.ts`, `keyMap/applyPlan.ts`, planning/validation of `mappingCreate/service.ts`, gates of `mappingCheck.ts` / `mappingChecks/service.ts`, domain half of `keyMap.ts`). Owners: `dwh-pipeline::{mapping_apply,mapping_create,mapping_check}`, `dwh-engine::{mapping_tuple_plan,mapping_check_remap}`; Host commands `mapping_tuple_plan`, `mapping_apply_plan`, `mapping_create_plan`, `mapping_check_gate` (db-free, tagged `op`, ts-rs DTOs). Application: `mappings/mappingHost.ts` (`createMappingService`, CAS `acceptMappingResult`).

Retained TS (each carries a source comment). Class: **P** presentation · **O** orchestration · **D** draft · **V** VIOLATION.

| Function / module | Class | Justification |
|---|---|---|
| `validateKeyMapEntries`, `buildApplyReviewState`, `confirmApplyReview`, `parseFromToPaste`, `emptyKeyMap`, `mergeKeyMapProposals`, `mergeLensOutputCells`, `mergeFromValuesIntoMap`, `planMapFillFromLens`, `keyMapEntrySnapshotKey` (`keyMap.ts`) | D | Editor draft / review-grid state; durable validity is Rust (`KeyMapDef::validate`, `mapping_apply_plan`). |
| `inferCheckAttrsFromJoin`, `restoresForPair` | D | Wizard/editor defaults; Rust re-validates on commit. |
| `joinLensTuple` `tupleMappingBlock` mirror | D | Draft display of Rust refusal; no eligibility rules. |
| Tab-session merge, save results, `resolveKeyMapConnection` | O | Sequencing / context composition. |
| `frozenRemapFingerprint`, `confirmContextStillValid`, `stageFrozenRemapChanges` | O | Staleness bookkeeping around Rust `confirm`; `liveMapRevision` is a Rust-minted opaque token. |
| `labMappingCheck`, `ensureLabCheck`, `newCheckRunId`, `appendMappingCheck` | O | Seeding + id/clock supply (Rust is deterministic). |
| `useJoinMapBindings`, `commitMappingEdit`, `acceptProjectEdit` (`App.tsx`) | O | Debounced Host index fetch + reducer CAS publication (`STALE_MAPPING_RESULT`). |
| Cohort predicate / SQL builders, `deltaLabel`, `summarizeCellDeltas`, `describeRecordedRun`, `aggregateCellsFromOverview`, `cellsFromQualitySummary` | P | Rendering / SQL text for inspection. |
| `listLocalQueries`, `isLocalQueryId`, `selectableOutputColumns`, `plannedOutputColumns`, `excludedByLastFields`, `workspaceQueryDefsFingerprint` | P | Wizard presentation helpers. |
| `findJoinHostsForMap`, `resolveAttrsJoinBinding`, `resolveActiveMappingCheck`, `planCheckInspect`, `wiredMapKeyLabels`, `projectMatchingBaseline` | P | Filters over Host-supplied binding index / resolution. |
| `normalizeAttrsProjection`, `updateMappingCheckProjection` (`mappingCheck.ts`, `mappingChecks/service.ts`) | **V** | Duplicates Rust `mapping_check::normalize_attrs`; the check-edit path should become a Host op. |
| `applyNormalizeToWorkspace`, `upsertNormalizeBeforeJoin` (`keyMap.ts`, used by `App.tsx handleApplyNearMiss`) | **V** | NormalizeKey graph mutation not yet migrated (outside Phase D). |

---

## Aggregate counts (audit-time)

| Class | Count (register rows) |
|-------|----------------------:|
| ELIMINATE | 5 (X-001–004, X-010; toWire as X-002) |
| GENERATE | 5 (X-005–007, X-015, parts of X-004) |
| MOVE DOMAIN OPERATION TO RUST | 3 (X-008, X-009, parts of X-004) |
| RETAIN WITH JUSTIFICATION | 4 (X-011–014) |

Residual **RETAIN** items are presentation/workflow/transport — not parallel domain IR.
