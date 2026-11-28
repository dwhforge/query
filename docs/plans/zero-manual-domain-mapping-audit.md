# Zero Manual Domain Model Mapping — Model-boundary audit

**Branch:** `feature/moving_to_rust`  
**Audit HEAD:** `ddece17443571070c79a0fe480aec31e766ff742`  
**Requirement:** Zero manual Rust ↔ TypeScript domain model mapping (supersedes Phase 0.1 “keep converters” posture).  
**Companion:** [exception register](zero-manual-domain-mapping-exceptions.md), [implementation plan](zero-manual-domain-mapping-plan.md).  
**ADR / OpenSpec:** [ADR-0056](../adr/0056-rust-domain-authority.md), [`openspec/changes/rust-domain-authority/`](../../openspec/changes/rust-domain-authority/).

**Status:** Audit for review. **No runtime changes in this deliverable.** Phase 1a / further domain migration **suspended** until this audit is accepted.

---

## Desired end state

```text
Rust domain models / directional DTOs
        │  ts-rs (existing 10.1 + serde-compat)
        ▼
packages/contracts (generated)
        │  direct import
        ▼
Application / UI / CLI / future MCP
```

TypeScript may own workflow, presentation, selection, cancellation, and external adapters — composed **with** generated contracts, not parallel IR copies.

---

## 1. ts-rs generation capability (installed: **10.1.0**)

| Crate | Dependency |
|-------|------------|
| `dwh-pipeline`, `dwh-engine`, `dwh-host` | `ts-rs = { version = "10.1", features = ["serde-compat"] }` → lockfile **10.1.0** |

### Already working in this repo

| Capability | Evidence |
|------------|----------|
| Nested structs + transitive `export_all_to` | `Project` → Workspace → QueryDef → TransformationStep → … |
| Adjacent tagged unions | `TransformationStep` `tag=type` / `content=payload` |
| Internally tagged enums | `HostError`, `KeyMapStorage`, mapping-check projections |
| Custom wire shape | `ObjectTarget` via `#[ts(type = "string \| {…}")]` |
| camelCase Host DTOs | `KeyMapDirtyDelta`, `KeyMapWhArgs` |
| Optional / nullable | `#[ts(optional)]`, `#[ts(optional = nullable)]` |
| Empty-skip fields | `#[ts(as = "Option<…>", optional)]` where serde-compat alone fails |
| `u64` → number | `#[ts(type = "number")]` |
| Skipped serialize field still inbound | `Project.root_path` `skip_serializing` + optional TS |

### Limitations (prefer Rust annotations / directional DTOs — not handwritten TS IR)

| Limitation | Mitigation |
|------------|------------|
| Custom serde enums need `#[ts(type=…)]` | Already used for `ObjectTarget` |
| `skip_serializing_if` not auto-`?` | Explicit `#[ts(as=Option, optional)]` (some MappingCheck fields still incomplete) |
| Maps → index signatures | Accept or `#[ts(type="Record<…>")]` |
| Container `type` override inlines deps | Document; keep `ObjectKind` in type string |
| Cannot express “deserialize-only” as distinct from outbound | **Directional DTOs** (InboundProject vs OutboundProject) if needed |
| Unstructured `serde_json::Value` Host args | First define Rust DTOs, then `TS` + export |

**Do not** introduce a second code-generation framework without a proven ts-rs 10.1 blocker.

Scripts: `frontend/scripts/export-ts-types.sh`, `check-generated-types.sh`; bins `export-ts`, `export-ts-host`.

---

## 2. Inventory — generated models (`packages/contracts`)

**~58 canonical exports** (+ 5 deprecated `Wire*` aliases). Groups:

| Group | Types (representative) |
|-------|------------------------|
| Project IR | `Project`, `Workspace`, `QueryDef`, `TransformationStep`, `ObjectTarget`, canvas, refs, destination/engine/dialect |
| Connections / sources | `ConnectionDef`, `SourceDef`, param structs, kinds |
| KeyMap | `KeyMapDef`, `KeyMapEntry`, `KeyMapStorage`, `KeyMapTimeMode`, authoring, dirty delta/baseline |
| Mapping checks | `MappingCheck*`, `CheckRun*`, attributions |
| PG import (partial) | `PgImportRegistry`, `ImportedRelation`, `RecordedWorkingQuery`, decisions/status |
| Host DTOs | `SaveProjectArgs`, `LoadProjectArgs`, `KeyMapWhArgs`, read/write result DTOs, `HostError` |

**Not generated today (handwritten TS or `Value` on Host):** Matching RPC families, dataset matching, join prepare/diagnostics/explain/fuzzy, preview result columns, most pg-import plan/scan/commit args, references status, export result bags, app settings/LLM, CLI `publicProject`.

---

## 3. Inventory — handwritten duplicate domain models

| Location | Role | Classification lean |
|----------|------|---------------------|
| `packages/application/src/models/pipeline.ts` | **Full parallel Project IR** (~30 types); looser optionality than wire | **ELIMINATE** as SoT → use contracts; helpers only |
| `packages/application/src/models/pgImport.ts` | Registry duplicate + plan/scan types | Registry → contracts; plan/scan → **GENERATE** |
| `packages/application/src/mappings/dirtyDelta.ts` | Dirty delta duplicate (stricter requiredness) | **ELIMINATE** → contracts (+ form Partial if needed) |
| `packages/ui/src/lib/pgImport.ts` | **Second full copy** + refuse helpers | Types → contracts/Application; refuse → **MOVE TO RUST** or thin messaging |
| `packages/ui/src/types/pipeline.ts` | Re-export Application | Retarget to contracts after cutover |
| `packages/ui/src/types/generated/*` | Re-export contracts | Keep |
| `packages/application/src/matching/hostTypes.ts` | Matching/fuzzy/dataset RPC shapes | **GENERATE** from Rust |
| `packages/application/src/diagnostics/joinHost.ts` | Join prepare/diag DTOs | **GENERATE** |
| Bridge-local RPC interfaces | Explain/near-miss/export/reference/settings | **GENERATE** or RETAIN presentation-only |
| `hosts/cli` | Uses Application types; no third IR | Cut over with Application |

---

## 4. Inventory — manual mapping functions

| Location | Functions | Classification lean |
|----------|-----------|---------------------|
| `packages/application/src/wire/toWire.ts` | `toWire*`, `saveProjectArgs`, `keyMapWhArgs` | **ELIMINATE** after Wire-as-document (see §6) |
| `hostOperations` / bridge callers | Invoke converters or skip them | Align all Host paths on contracts |
| `migrateProject` / `emptyProject` | Defaults + legacy migration | Defaults/migration → **MOVE TO RUST** where authoritative; keep thin TS orchestration |
| Scattered `?? "from"` / `storage ?? seed` / `path_kind ?? absolute` | Duplicated serde defaults | **ELIMINATE** duplicates; rely on Rust defaults + Wire types |
| `toWire.ts:264` `as WireTransformationStep` | Passthrough assertion | Goes away with Wire-typed steps |
| Bridge `as Record<string, unknown>` | Transport erase | Legitimate at transport only |

**Inbound:** no `fromWire*`. Host JSON is treated as Application `Project` after load — another ownership smell; load results should be typed as contracts.

---

## 5. Can `toWire.ts` be removed entirely?

**Yes — as an architectural target.** It must not be assumed permanent.

| Option | Zero mapping for equivalent shapes? | Verdict |
|--------|--------------------------------------|---------|
| **(A) Wire-as-document** — Application uses `@dwhforge/contracts` for Project IR; incomplete editor state is `Partial`/form-local or Rust draft DTO | Yes for durable IR | **Preferred** |
| **(B) Rust draft DTOs** + generated TS | Still needs Draft→Wire somewhere | Only if many hosts accept drafts and Rust owns defaulting |
| **(C) Keep toWire** | No | Reject as default |

Phase 0.1 converters fixed unchecked casts but **institutionalized a second IR**. That conflicts with this requirement.

**Acceptance for deletion:** Application (and CLI) compile with contracts as Project/KeyMap/Workspace types; save/preview/keymap paths pass contract-typed values; negative compile tests still catch incomplete wire payloads; no recursive field mapping module remains.

---

## 6. Proposed eliminations / generations / Rust moves (summary)

| ID | Item | Class |
|----|------|-------|
| E1 | Application `pipeline.ts` domain interfaces | **ELIMINATE** → import contracts; keep pure helpers |
| E2 | `dirtyDelta.ts` parallel types | **ELIMINATE** |
| E3 | `toWire.ts` entire module | **ELIMINATE** after E1 |
| E4 | UI `pgImport.ts` type duplicate | **ELIMINATE** |
| E5 | Bridge vs hostOperations dual construction | **ELIMINATE** divergence — one typed façade |
| G1 | Matching Host DTOs + engine types with TS | **GENERATE** |
| G2 | Join prepare/diagnostics/explain/fuzzy DTOs | **GENERATE** |
| G3 | PreviewResult / column metadata | **GENERATE** |
| G4 | Pg-import plan/scan/commit DTOs | **GENERATE** |
| G5 | Reference status / export result DTOs | **GENERATE** |
| G6 | Fix MappingCheck optional attrs annotations | **GENERATE** (annotation fix) |
| G7 | Export `MatchingCapsDto` (already has TS) | **GENERATE** |
| M1 | `migrateProject` / format migration | **MOVE DOMAIN OPERATION TO RUST** (load path already migrates; stop reimplementing in TS) |
| M2 | KeyMap/PG write-refusal gates in UI | **MOVE DOMAIN OPERATION TO RUST** (enforce at Host; TS messaging only) |
| M3 | Identity allocation if treated as domain | Evaluate **MOVE** vs host-local UUID (exception analysis) |
| R1 | Workbench tabs, selection, cancellation, layout | **RETAIN WITH JUSTIFICATION** |
| R2 | MatchingTabSession / KeyMap editor session | **RETAIN** session; compose with contract KeyMapDef |
| R3 | Transport envelope unpack | **RETAIN** (adapter, not domain) |
| R4 | CLI `publicProject` redacted summary | **RETAIN** presentation projection |

---

## 7. Verification requirements (for later implementation slices)

- `types:check` freshness; Serde fixtures for directional shapes  
- Project save/load + legacy migration + external references  
- Mapping / Matching compatibility  
- Compile-time rejection of incompatible payloads  
- Desktop + CLI consume **generated** contracts for IR  
- Adding a Rust field must not require editing parallel TS models/converters  
- No `unknown`/`any`/unchecked generics for known structured contracts  
- No extra RPC/process/serialization layer; preserve editor responsiveness  

---

## 8. Scope control

- No repository restructure  
- No new intermediate model layer  
- No wholesale TypeScript→Rust rewrite  
- No Phase 1a / domain migration until this audit is reviewed  
- No new codegen framework without proven ts-rs limitation  

---

## 9. Deliverables index

| Doc | Purpose |
|-----|---------|
| This file | Full audit |
| `zero-manual-domain-mapping-exceptions.md` | Residual mapper register (required fields) |
| `zero-manual-domain-mapping-plan.md` | Ordered implementation plan |
| ADR-0056 + OpenSpec + AGENTS.md | Principle: zero manual domain mapping |
