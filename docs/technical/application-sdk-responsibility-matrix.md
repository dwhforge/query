# Application SDK responsibility matrix

Baseline: `abfe796d254bcdde4992542fe1cb95699f15d221` (`feature/repository-layout`).  
ADR: [ADR-0055](../adr/0055-application-sdk-and-hosts.md).

Legend — **Target**: `application` | `ui` | `contracts` | `node-adapter` | `desktop` | `cli` | `split`.  
**Reuse**: Desktop / CLI / future MCP. **Extract**: mechanical | decompose.

## Summary

| Area | Target | Extract | Notes |
|------|--------|---------|-------|
| Generated wire DTOs | `contracts` | mechanical | Move `packages/contracts` → `packages/contracts` |
| Query editing ops/service | `application/queries` | mechanical | Already pure; CLI already consumes service |
| Matching pure modules | `application/matching` | mechanical | No React imports in listed files |
| Project lifecycle/controller | `application/projects` | mechanical→decompose | File dialogs stay host/UI |
| KeyMap / mapping create/checks | `application/mappings` | mechanical | Editor chrome stays UI |
| Join diagnostics controller | `application/diagnostics` | mechanical | `useJoinDiagnostics` → UI |
| Query preview controller | `application/queries` | mechanical | `useQueryPreview` → UI |
| `bridge.ts` invoke wrappers | `application` + ports | **decompose** | Inject `HostClient`; drop dialog coupling |
| `platform.ts` / `setHostPlatform` | ports + UI/desktop shim | **decompose** | Split invoke vs desktop chrome; retire global for headless |
| `App.tsx` orchestration | mostly `ui` | **decompose** | Extract ops incrementally into application |
| React components/hooks | `ui` | mechanical | `frontend/app` → `packages/ui` |
| CLI `LocalHost` | `node-adapter` | mechanical | Explicit bin paths |
| Electron main RPC spawn | `desktop` (+ optional adapter reuse) | decompose if unifying | Keep IPC boundary |
| CLI argv/JSON/exit/opt-in | `cli` | stay | |

## Detailed matrix

| Current path | Target | Deps | Extract | Reuse D/C/M | TS-only invariant |
|--------------|--------|------|---------|-------------|-------------------|
| `packages/contracts/*` | `contracts` | none | mechanical | yes/yes/yes | no (Rust SoT) |
| `frontend/app/src/types/pipeline.ts` (+ hand types) | `application` models / stay typed in app until split | none/react-free | decompose | yes/yes/yes | partial (project shape helpers) |
| `frontend/app/src/types/generated/*` | re-export `contracts` | contracts | mechanical | yes/yes/yes | no |
| `app/queryEditing/operations.ts` | `application/queries` | pipeline types | mechanical | yes/yes/yes | **yes** — graph integrity + join rules in TS |
| `app/queryEditing/service.ts` | `application/queries` | operations | mechanical | yes/yes/yes | **yes** — stale revision gate |
| `app/matching/{basic,advanced,reviewLogic,persistSave,commitSave,runTrial,types,executionPolicy,sessionEvaluation,setEvaluation,estimateSampling,fullJoinContext,cascade,relationships,planDefaults,attributeSuggestions,semanticExpand,llmRank,abortable,fixtures,saveDatasetMapping}.ts` | `application/matching` | bridge/host later | mechanical | yes/partial/yes | **yes** — demo/live refusal, bulk eligibility, write refusals |
| `app/projectLifecycle.ts`, `projectController.ts` | `application/projects` | bridge | mechanical | yes/yes/yes | **yes** — fingerprint / replacement |
| `app/projectSessionReset.ts` | `ui` | React setters | stay | no | UI session reset ports |
| `app/queryNavigation.ts` | `application/queries` (UI shim) | pipeline | mechanical | yes | JOIN navigation identity |
| `app/workbench/tabs.ts` | `ui` | tabs | stay | no | UI navigation |
| `app/keyMap/*`, `mappingCreate/*`, `mappingChecks/*` | `application/mappings` | bridge | mechanical | yes/partial/yes | **yes** — apply-plan prep rules in TS |
| `app/joinDiagnostics/controller.ts` | `application/diagnostics` | bridge | mechanical | yes/partial/yes | partial |
| `app/joinDiagnostics/useJoinDiagnostics.ts` | `ui` | react | mechanical | no | no |
| `app/queryPreview/controller.ts` | `application/queries` | bridge | mechanical | yes/yes/yes | partial |
| `app/queryPreview/useQueryPreview.ts` | `ui` | react | mechanical | no | no |
| `lib/bridge.ts` | `application` facades + `ports.HostClient` | platform singleton | **decompose** | yes/yes/yes | **yes** — many refusals only in TS before invoke |
| `platform.ts` | ports + desktop/ui shim | — | **decompose** | invoke: yes; dialogs: desktop only | n/a |
| `components/**`, `App.tsx` | `ui` (+ extract ops) | react | incremental | no | some UX-only |
| `frontend/cli/src/host.ts` | `node-adapter` | node:net/child_process | mechanical | n/a / yes / yes | transport only |
| `frontend/cli/src/main.ts` command dispatch | `cli` + call application | node fs, LocalHost, queryEditing | decompose | CLI-only shell | **yes** — SQL/row-data opt-in |
| `frontend/desktop/electron/main.mjs` | `desktop` | electron | stay (+ optional adapter) | desktop | IPC allowlist |
| `frontend/desktop/electron/preload.cjs` | `desktop` | electron | stay | desktop | contextBridge surface |

## Matching React imports

Under `frontend/app/src/app/matching/`: **no** `react` / DOM imports in `.ts` modules listed above. React Matching UI lives under `components/` and `components/matching/`.

## CLI command → Application vs stay

| Command | Application SDK | Stay CLI |
|---------|-----------------|----------|
| `project create/inspect` | project helpers + types | argv, JSON shape |
| `project validate/export` | orchestration via HostClient | host lifecycle, paths |
| `connection add` | optional later | credentials/env policy |
| `query add/derive/step/group-by/join/focus` | **QueryEditingService** + project IO | parsing, SQL opt-in |
| `query describe/preview` | thin HostClient wrappers | row-data opt-in |
| `join diagnose` | HostClient + format | sample suppression |

## Electron vs Node Adapter overlap

Both spawn/connect to `dwh-host` with readiness + framed JSON. Electron additionally owns IPC to renderer and native dialogs. **Extract CLI adapter first**; unify Electron onto adapter only if behavior-preserving.

## Multi-instance risk

`setHostPlatform()` global: blockers for concurrent Application instances / MCP sessions. Application services for headless use must take `HostClient` explicitly. Compatibility shim may remain for UI bootstrap during migration.

Controllers (`QueryPreview`, `JoinDiagnostics`, `ProjectController`) already take ports but callers often inject bridge free functions that close over the singleton — fix with `createBridge(client)` / explicit `HostClient`.

## Audit refinements (2026-11-28)

From parallel audits (CLI/Electron transport, app/lib surface, matching purity):

| Finding | Implication |
|---------|-------------|
| `app/matching/**` has **no React/DOM** imports | Mechanical move after Host ports for hard-wired `llmChat` / retrieve / commit |
| `lib/bridge.ts` ↔ `matching/types` circular type import | Break before package split; wire DTOs → contracts / ports |
| `types/generated/` is hand shims over `@dwhforge/contracts` | Not SoT; prefer direct contracts imports over time |
| Most wire DTOs still hand-written in `bridge.ts` (~74 types) | Do **not** dump all into Contracts this change; extract incrementally |
| `lib/previewTransport` → `mappingCreate` back-edge | Move helper into Application before clean package edge |
| `joinDiagnostics/controller` imports UI panel types | Move those type aliases into Application |
| Electron duplicates ~70% of `LocalHost` (weaker framing/readiness) | Adapter first from CLI; Electron unify optional |
| LocalHost drops `error_detail` | Adapter should throw `HostRpcError` carrying ADR-0029 detail |
| CLI SQL/row-data/`DWHQ_ALLOW_*` | Stay CLI policy; SDK returns Results |
| `.dwhq-owned` / lock / hash | Primitives in node-adapter; policy stays CLI |
| Matching `Date.now`/`Math.random` for ids/tokens | Inject clock/id port when extracting |
| `matchingCaps.ts` duplicates Rust caps | Prefer Host RPC / contracts long-term; sync comment today |
| UI-only in `app/`: `projectSessionReset`, `workbench/tabs`, `use*` hooks | Stay UI |
| `attributeSuggestions`, `fixtures`, cascade labels | UI / demo, not core Application |

### Extraction order (locked)

1. Contracts path move + exporters.
2. Pure leaves: `queryEditing`, `setEvaluation`, `estimateSampling`, `planDefaults`, `joinLensTuple`/`Confirm`, `abortable`.
3. `HostClient` + ports for matching hard-wires (`llmChat`, retrieve, accept/commit).
4. Decompose `types.ts` / `reviewLogic` / `bridge` incrementally.
5. Node-adapter from CLI `LocalHost` (stricter framing); Electron later.
6. CLI cutover off `@dwhforge/app` / UI.

## TS-only integrity (follow-up candidates, not migrated now)

1. Query graph edit integrity + stale revision (`queryEditing`).
2. Matching demo/live write refusals and bulk eligibility; ADR-0047 demo-never-writes.
3. CLI SQL / row-data opt-in gates.
4. Pre-invoke Mapping/Matching context refusals in `bridge` / App orchestration.
5. `keyMap` effective-columns / composite rules; mapping check freeze session shapes.
6. LocalHost/Electron `error_detail` loss on CLI path.

Direct Rust Host callers can bypass these unless hosts always go through Application.
