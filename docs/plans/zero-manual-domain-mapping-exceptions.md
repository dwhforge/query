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

### X-017 — Fixture provenance boundary

| Field | Content |
|-------|---------|
| Location | `fixtures.ts`, `executionPolicy`, `commitSave` `wireProvenance` |
| Semantic difference | Demo uses `fixture`; Host enum is `fuzzy\|llm\|manual\|carried_over`; commit maps fixture→manual **after** write refusal |
| Recommendation | **RETAIN WITH JUSTIFICATION** short-term (demo never writes); **MOVE** durable taxonomy if fixture proposals ever reach Host without refusal |
| Acceptance | Demo/`fixture` cannot materialize; no silent coerce on live write path |

### X-018 — `mapKeyToken` dual algorithm

| Field | Content |
|-------|---------|
| Location | TS `JSON.stringify`; Rust `parts.join("\0")` |
| Recommendation | **RETAIN** client-local indexing only; never send TS tokens as Host keys |
| Acceptance | Wire always sends `string[]`; Host re-tokens |

### X-019 — Advanced/Basic projection transforms

| Field | Content |
|-------|---------|
| Location | `advanced.ts`, `runTrial.ts`, `commitSave.ts` |
| Recommendation | **ELIMINATE** mere `planToWire` clones (done / deprecated identity). **RETAIN** `adaptAdvancedSnapshot` / `buildEnrichment` as orchestration. **MOVE** per-decision accept loop → Phase 1b batch |
| Acceptance | Commit gates typed to contracts |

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
| Semantic difference | Overlaps Rust `migrate_project_document` / serde defaults |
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
| Recommendation | **RETAIN WITH JUSTIFICATION** (client-proposed where contract allows); helpers temporary pending identity slice — not permanently TS-owned |
| Acceptance | ADR note; no separate UUID generation RPC |

### X-015 — MappingCheck projection optional attrs

| Field | Content |
|-------|---------|
| Location | Rust `MappingCheckProjection` attrs vecs without full `#[ts(optional)]` |
| Source | Generated TS marks some skip-able fields required |
| Target | Wire may omit |
| Generation limitation | serde-compat gap |
| Alternative | Add Rust `#[ts(as=Option, optional)]` |
| Recommendation | **GENERATE** (annotation fix) |
| Acceptance | Fixture omit attrs; TS optional |

---

## Aggregate counts (audit-time)

| Class | Count (register rows) |
|-------|----------------------:|
| ELIMINATE | 5 (X-001–004, X-010; toWire as X-002) |
| GENERATE | 5 (X-005–007, X-015, parts of X-004) |
| MOVE DOMAIN OPERATION TO RUST | 3 (X-008, X-009, parts of X-004) |
| RETAIN WITH JUSTIFICATION | 4 (X-011–014) |

Residual **RETAIN** items are presentation/workflow/transport — not parallel domain IR.
