# Agent instructions — DWHForge Query

All coding agents (Cursor and others) must follow this.


## Repository layout

| Area | Path | ADR |
|------|------|-----|
| Rust workspace | `backend/` (artifacts in repo-root `target/`) | ADR-0054 |
| Application SDK / UI / contracts / node-adapter | `packages/{application,ui,contracts,node-adapter}/` | **ADR-0055** (layout; in flight: `openspec/changes/application-sdk/`) |
| Desktop / CLI hosts | `hosts/{desktop,cli}/` | ADR-0055 |
| Generated wire TS | `packages/contracts/` | ADR-0055 / ADR-0029 |
| Domain semantics (authoritative) | `backend/crates/{dwh-pipeline,dwh-engine,dwh-host}/` | **ADR-0056** |
| Infra scripts | `infra/scripts/` | ADR-0054 |
| OpenCode | `integrations/opencode/` | ADR-0053 |

Commands: root `npm ci` / `npm run …`. Rust: `(cd backend && cargo …)`. Tooling scripts remain under `frontend/scripts` temporarily. Artifacts: `dist/desktop/`, `dist/cli/`, repo-root `target/`.

## Architectural responsibility (ADR-0056)

**Primary criterion for logic placement is architectural responsibility**, not function size, computational complexity, implementation convenience, or RPC granularity.

| Owner | Responsibility |
|-------|----------------|
| **Rust** (`dwh-pipeline` / `dwh-engine`; Host commands in `dwh-host`) | Domain models, identity, validation, state-transition legality, graph mutations, mapping semantics, matching decision eligibility, semantic metrics, computation, transactional persistence, authoritative concurrency |
| **TypeScript Application SDK** | Application sequencing, context composition, external integrations, cancellation orchestration, interoperability |
| **Hosts / node-adapter** | Transport, process lifecycle, protocol adaptation; CLI security opt-ins |
| **React UI** | Presentation, draft controls, tabs, layout, user interaction — not authoritative business rules |

Draft validity ≠ executable validity ≠ durable mutation validity (Rust defines these). Prefer coarse typed domain commands; do not sync-RPC on every keystroke. Reuse existing Rust; do not duplicate domain rules in UI/CLI/Application. Do not restructure packages/hosts for domain moves. Do not wholesale-port TypeScript to Rust — migrate by reviewed vertical slices ([audit](docs/technical/rust-domain-migration-audit.md), OpenSpec [`rust-domain-authority`](openspec/changes/rust-domain-authority/)).

**Zero manual domain model mapping:** TypeScript MUST consume `@dwhforge/contracts` (ts-rs from Rust) directly for equivalent domain structures. Do not maintain parallel TypeScript IR copies or conversion modules “for convenience.” Prefer Rust `#[ts]` annotations / directional DTOs over handwritten models. Residual mappers require an exception register entry ([zero-manual audit](docs/technical/zero-manual-domain-mapping-audit.md)). Target: Rust models → generated contracts → direct TS use.

**Canonical models only ([ADR-0057](docs/adr/0057-canonical-domain-no-dual-representation.md)):** Prefer the cleanest domain shape. Remove obsolete fields rather than deprecating them; remove redundant representations rather than canonicalizing between them at runtime. **No automatic project document migration:** only the CURRENT `format_version` (`PROJECT_FORMAT_VERSION`, 6) is supported; missing/older/newer documents are refused (unsupported), not upgraded — no `migrate_v*`, no legacy fold types. Keep `format_version` for unsupported-version detection. Pre-production: legacy customer compatibility is not a constraint. Ask: if we designed DWHQuery today, would this model look like this?

ADR-0056 supersedes ADR-0055 **only** where Application was treated as authoritative for domain semantics; package/host layout from ADR-0055 remains.

## ADR + OpenSpec (required)

Product decisions and behavior contracts are not optional context.

| Layer | Path |
|-------|------|
| Architecture decisions | [`docs/adr/`](docs/adr/) |
| Product / IR | [`docs/technical/DESIGN.md`](docs/technical/DESIGN.md), [`docs/technical/SPEC.md`](docs/technical/SPEC.md) |
| Doc layout policy | [`docs/documentation-policy.md`](docs/documentation-policy.md) — only `adr` / `technical` / `plans` / `methodology` |
| In-flight changes | [`openspec/changes/<id>/`](openspec/changes/) — proposal, delta `specs/`, design, tasks |
| Merged SoT | [`openspec/specs/`](openspec/specs/) — **completed** changes must land here |
| Index | [`openspec/README.md`](openspec/README.md) |

**Done means merged:** when an OpenSpec change is finished, merge `changes/<id>/specs/` into `openspec/specs/`. Do not leave completed work only under `changes/`.

`docs/technical/SPEC.md` ≠ `openspec/specs/` (product IR vs OpenSpec capability contracts).

**Rules (full text):** [`.cursor/rules/adr-openspec.mdc`](.cursor/rules/adr-openspec.mdc) (`alwaysApply`).

### Short checklist

1. Before non-trivial work: read **ADRs** (including **ADR-0056** ownership), **`openspec/specs/`**, and any active OpenSpec change.
2. New product decision → **ADR**.
3. Behavior change → update change **proposal / specs / tasks**; stay in scope.
4. Review order: proposal → specs → design → tasks.
5. Change finished → **merge into `openspec/specs/`**.
6. Do not contradict **Accepted** ADRs. Place new domain rules in **Rust**, not Application/UI, unless ADR-0056 assigns them elsewhere.

### Active OpenSpec changes

- [Rust domain authority](openspec/changes/rust-domain-authority/tasks.md) — [ADR-0056](docs/adr/0056-rust-domain-authority.md). Zero manual domain mapping ([audit](docs/technical/zero-manual-domain-mapping-audit.md)); **Phase 1a accepted**; **Phase 1b Matching** authorized. Open residuals: [`matching-authority-residuals`](docs/plans/matching-authority-residuals.md). Strong contracts; no repo restructure / no wholesale TS rewrite. See also [domain migration audit](docs/technical/rust-domain-migration-audit.md).

- [Application SDK and Hosts](openspec/changes/application-sdk/tasks.md) — [ADR-0055](docs/adr/0055-application-sdk-and-hosts.md). Extract Application / contracts / node-adapter / UI packages and Desktop/CLI hosts; CLI must not depend on UI; architecture CI. See [matrix](docs/technical/application-sdk-responsibility-matrix.md). Domain authority follow-on: ADR-0056.

- [Unified Matching Workspace](openspec/changes/unified-matching-workspace/tasks.md) — [ADR-0051](docs/adr/0051-unified-matching-workspace.md). Delivered Basic/Advanced live and Lens Candidates contracts merged into capability specs; residual acceptance remains open. One existing Matching tab/review/decision ledger; JOIN-bound atomic Mapping + Apply; Suggest Right remains modal. See [report](openspec/changes/unified-matching-workspace/report.md).

- [Unified Batch Tuple Matching](openspec/specs/unified-batch-tuple-matching/spec.md) — [ADR-0050](docs/adr/0050-unified-batch-tuple-matching.md), implemented/merged; [report](openspec/changes/unified-batch-tuple-matching/report.md). **Find Matches** supersedes legacy Auto/Quick match primary batch UI, with explicit full-tuple decisions and atomic Mapping + Apply. Fingerprint is LOCAL-only definitions, not detection of external file/database content changed in place. Suggest Right unchanged; ADR-0051 unifies contextual and batch review.
- [Unified Suggest Right](openspec/specs/unified-suggest-right/spec.md) — [ADR-0049](docs/adr/0049-unified-suggest-right.md), merged; single-source full-tuple review remains distinct from Find Matches batch.
- `openspec/specs/matching-workspace/` — ADR-0044 Matching workspace (merged); change notes in `openspec/changes/matching-workspace/`; ADR-0051 supersedes the separate Lens/contextual UI: Find Matches opens one Matching tab; English UI.
- `openspec/specs/project-relative-load-paths/` — ADR-0043 relative Load paths + path_kind (merged)
- `openspec/specs/join-lens-in-place-confirm/` — ADR-0042 Join Lens in-place confirm (merged)
- `openspec/specs/heavy-preview-sample/` — ADR-0041 heavy preview sample + Load full (merged)
- `openspec/specs/postgres-schema-import/` — ADR-0040 Postgres schema import (merged)
- `openspec/specs/help-lab/` — ADR-0039 Help Lab catalog + recon flagship (merged)
- `openspec/specs/keymap-apply-*` — ADR-0038 ApplyPlan / prepare-validate-execute (merged)
- `openspec/specs/query-backed-keymap/` — ADR-0036 query-backed KeyMap SoT (merged)
- `openspec/specs/keymap-multi-output-*` — ADR-0037 multi-output KeyMap (merged)
- `openspec/changes/query-based-mapping-create/` — ADR-0034 query-based KeyMap create (v0.3.1)
- `openspec/changes/return-and-edit-foundation/` — ADR-0018 foundation
- `openspec/changes/join-key-mapping/` — ADR-0020 KeyMap / near-miss
- `openspec/changes/app-options-recent/` — ADR-0021 Options + Open Recent
- `openspec/specs/dbt-setup-onboarding/` — ADR-0023 first-run / Options dbt install (merged)
- `openspec/specs/keymap-composite-*` — ADR-0024 composite From + multi-key Join Auto (merged)
- `openspec/specs/project-references/` — ADR-0025 references between saved projects (merged)
- `openspec/specs/mapping-quality-overview/` — ADR-0026 Help-lab overview (merged)
- `openspec/specs/mapping-quality-checks/` — ADR-0027 MappingCheck / CheckRun closed loop (merged)
- `openspec/specs/typed-wire-contract/` — ADR-0029 ts-rs / typed HostError (merged)
- `openspec/specs/project-format-version/` — ADR-0030 project `format_version` (merged)
- `openspec/specs/execution-lifecycle/` — ADR-0031 DuckDB ownership / cancel / stale replies (merged)
- `openspec/specs/ui-host-decomposition/` — ADR-0032 checks / KeyMap / host commands (merged)
- `openspec/specs/mapping-data-plane/` — ADR-0033 source maps without row bodies (merged)
- `openspec/specs/keymap-stewardship-shapes/` — ADR-0028 attrs + optional range SCD (merged)
