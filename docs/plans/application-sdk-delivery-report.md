# Application SDK extraction — delivery report

Branch: `feature/application-sdk`  
Baseline branch: `feature/repository-layout` @ `abfe796d254bcdde4992542fe1cb95699f15d221`  
Final tip: `125ed36` (docs pin) atop `403efa0` (acceptance tests). Baseline `abfe796`.

## Commits (reviewable sequence)

1. `ba79b9a` — ADR-0055 + responsibility audit  
2. `d7c21e4` — contracts → `packages/contracts` + SDK scaffolds  
3. `08cbc8d` — Query Editing → `@dwhforge/application`; CLI → application + node-adapter  
4. `8c78967` — UI → `packages/ui`; hosts → `hosts/{desktop,cli}`; root npm workspace  
5. (follow-up) isolation/equivalence tests, Electron duplication note, HostProcess close hardening, this report  

## Actual tree (TypeScript)

```text
packages/
  application/   @dwhforge/application
  contracts/     @dwhforge/contracts
  node-adapter/  @dwhforge/node-adapter
  ui/            @dwhforge/ui
hosts/
  desktop/       @dwhforge/desktop
  cli/           @dwhforge/cli
frontend/        tooling island (scripts, e2e, Playwright configs)
backend/         Cargo workspace (unchanged placement)
```

Root `package.json` workspaces: `packages/*`, `hosts/*`. Single lockfile at repo root.

## Responsibility matrix

See `docs/plans/application-sdk-responsibility-matrix.md` (audit). Summary:

| Concern | Location | Reusable by CLI/MCP |
|---------|----------|---------------------|
| Query Editing ops + service | `packages/application/src/queries/` | Yes |
| Pipeline / pgImport models | `packages/application/src/models/` | Yes |
| KeyMap dirty delta types | `packages/application/src/mappings/` | Yes |
| Host framed RPC + process | `packages/node-adapter` | Yes (Node) |
| Wire DTOs | `packages/contracts` | Yes |
| React / workbench / Matching UI | `packages/ui` | No |
| Electron main/preload/pack | `hosts/desktop` | No |
| Argv / JSON / exit / opt-in | `hosts/cli` | No |

## Package dependency graph (enforced)

```text
desktop → ui → application → contracts
cli → application → contracts
cli → node-adapter
desktop → application, contracts
```

Forbidden edges checked by `npm run test:architecture` (`infra/scripts/check-package-architecture.mjs`), wired in CI.

## Public Application SDK surface

`@dwhforge/application` exports (deliberate):

- `HostClient` port type  
- Pipeline + pgImport models  
- `KeyMapDirtyDelta` / `KeyMapDirtyBaseline`  
- `createQueryEditingService(project)` and free functions: `deriveQuery`, `applyJoin`, `appendStep`, `removeQuery`, …  
- Graph helpers / `QUALITY_JOIN` / navigation helpers used by editing  

No wildcard package export of all internals.

## Extracted capabilities

- Query creation/derivation, steps, JOIN, removal, revision/stale checks  
- CLI Host transport via Node Adapter  
- Contracts path + Rust `#[ts(type=…)]` → `@dwhforge/application`  

## Remaining business logic in UI / CLI

- **UI:** Matching workflows, project controller, bridge/platform singleton, diagnostics controllers, workbench tabs, all React  
- **CLI:** argv parsing, JSON envelopes, SQL/row opt-in, credential env policy, command dispatch  
- **Electron main:** still owns its own RPC client (documented duplication)

## Rust invariant gaps (TS-only)

Unchanged from audit: CLI SQL/row opt-in, some navigation/stale UX gates, Matching review UX rules. Direct Host RPC can still bypass TS opt-in if invoked outside Application/CLI policy. Follow-up: promote critical gates to Rust where security-sensitive.

## Verification

| Gate | Result |
|------|--------|
| `npm ci` / install at root | OK |
| `npm run test:architecture` | OK |
| `npm run typecheck` | OK (application, ui, desktop) |
| `npm run test:unit` | OK (includes isolation + cross-host equivalence) |
| `npm run cli:build` + `cli:test` | OK |
| `npm run build` (desktop) | OK → `dist/desktop/` |
| Electron e2e / portable / OpenCode | Not fully re-run in this session (path updates done; run on clean CI) |
| Rust / contract freshness | exporters updated; run `npm run types:check` in CI |

## Performance (refactored snapshot)

Methodology: production desktop Vite build + bundled CLI; 7× `node dist/cli/dwhq.mjs --help` on warm disk. No claim of improvement vs baseline without paired baseline rebuild on the same machine.

| Metric | Refactored |
|--------|------------|
| CLI `--help` median | ~0.028 s (n=7, range ~0.026–0.033) |
| CLI bundle | 50 534 bytes |
| Desktop main JS | 1 309 633 bytes |
| Desktop CSS | 114 633 bytes |

No extra processes, IPC hops, or HTTP boundaries introduced. Application runs in-process with host.

## Deviations

1. Electron main not yet switched to `@dwhforge/node-adapter` — see `docs/plans/application-sdk-electron-adapter-note.md`.  
2. Tooling remains under `frontend/scripts` + Playwright island (not fully moved to `infra/scripts`).  
3. Matching / project / diagnostics Application extraction is incremental; Query Editing was the first full cluster.  
4. Contracts still type-reference `@dwhforge/application` for incomplete wire fields (no package.json edge; documented until full Rust export).

## Readiness

| Target | Status |
|--------|--------|
| Containerized CLI | Ready path: Node + `dwh-host` via `DWHQ_HOST_BIN` (no repo tree required at runtime for CLI bundle) |
| Containerized Desktop | Portable pack scripts updated for `hosts/desktop`; validate on CI |
| Future MCP | Architecture allows independent Application instances + explicit HostClient; MCP not implemented |

## Not merged

Do not merge into `feature/repository-layout` from this task; keep `feature/application-sdk` for review.

## Completion pass (post-8ac9202)

Tip before this write-up will be updated at commit time. Added:

- Contracts opaqueWire (no Application imports)
- Matching leaf modules + project lifecycle in Application
- `createApplication` / HostOperations / injectable bridge HostClient
- Source-level architecture checks + self-test
- HostProcess lifecycle hardening + HostTransportError with error_detail
- CLI host ops via Application; dual-HostClient isolation test
- Verification: typecheck, unit (incl. isolation), architecture, cli:test, desktop build

