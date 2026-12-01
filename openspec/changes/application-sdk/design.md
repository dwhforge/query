# Design: Application SDK extraction

## Approach

1. **Contracts first** — relocate generated TS to `packages/contracts`; update exporters/CI.
2. **Application** — move already-pure modules (`queryEditing`, matching core, keyMap services, project lifecycle) behind explicit ports (`HostClient`). Prefer existing service factories (`createQueryEditingService`) over a mandatory god-facade.
3. **Node Adapter** — lift CLI `LocalHost` to `@dwhforge/node-adapter` with explicit host binary path; CLI and (optionally later) Electron consume it.
4. **UI + Hosts** — `frontend/app` → `packages/ui`; `frontend/desktop` → `hosts/desktop`; `frontend/cli` → `hosts/cli`. Root workspaces.
5. **CLI cut** — CLI depends on application + node-adapter + contracts only (no UI/React).
6. **Enforce** — CI script fails on forbidden package dependency edges.
7. **Verify** — existing gates + cross-host equivalence + isolation + performance vs baseline `abfe796`.

## Ports

```typescript
export interface HostClient {
  invoke<T>(command: string, args?: Record<string, unknown>): Promise<T>;
}
```

Desktop chrome (dialogs, reveal, window) stays outside Application. UI may keep a bootstrap shim that sets both HostClient and desktop ports for the React tree during migration.

## Performance

In-process Application; same Host process lifecycle; no new RPC/HTTP layers. Measure startup, preview, diagnostics, matching, mapping save, bundle sizes, RPC counts.

## Risks

- `bridge.ts` / App orchestration decomposition may miss a refusal rule → covered by existing unit/E2E.
- Electron adapter unification deferred if behavior risk high.
- Path churn in scripts/CI — checklist in tasks.md.
