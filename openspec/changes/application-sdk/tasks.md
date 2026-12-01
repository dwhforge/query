# Tasks: Application SDK

Baseline: `abfe796d254bcdde4992542fe1cb95699f15d221`

## 1. Audit + ADR

- [x] Responsibility matrix (`docs/technical/application-sdk-responsibility-matrix.md`)
- [x] ADR-0055 Accepted (+ implementation status section)
- [x] OpenSpec change scaffold
- [x] Note ADR-0054 TS layout superseded

## 2. Contracts + Application

- [x] Move generated contracts → `packages/contracts`
- [x] Create `@dwhforge/application` scaffold
- [x] Move queryEditing + dependency cluster into application; shims at old paths
- [x] HostClient port + `createApplication` / `createHostOperations`; UI `setBridgeHostClient` compat
- [x] Contracts opaqueWire — no Application/UI type imports
- [x] Matching leaves + project lifecycle in Application
- [x] Application unit tests (existing + isolation + cross-host + dual HostClient)

## 3. Node Adapter

- [x] Scaffold `@dwhforge/node-adapter` (`HostProcess` / LocalHost)
- [x] CLI uses adapter; drop in-tree host.ts
- [x] Document Electron duplication if not unified
- [x] Harden HostProcess lifecycle (start guard, failed-start cleanup, error_detail, idempotent close)

## 4. UI + Hosts + root npm

- [x] `packages/ui` from `frontend/app`
- [x] `hosts/desktop`, `hosts/cli`
- [x] Root workspaces + single lockfile
- [x] CLI depends on application+adapter+contracts only
- [x] CLI validate/preview/diagnose/export via Application host ops

## 5. Infra

- [x] Architecture dependency CI (package.json + source imports + `--self-test`)
- [x] Update paths: CI, Vite, Electron, portable, Playwright, OpenCode, scripts, docs, AGENTS.md
- [ ] Artifact independence preserved (re-run on CI)

## 6. Acceptance

- [x] Core verification gates (typecheck, unit, architecture, CLI contract, desktop build)
- [x] Cross-host semantic equivalence tests
- [x] Instance isolation test (dual HostClient)
- [x] Performance snapshot + methodology in delivery report
- [x] Final delivery report updated
- [ ] Merge delta into `openspec/specs/application-sdk/spec.md` when change fully accepted
- [ ] Electron e2e / portable / OpenCode full gates on clean CI

## Remaining product debt (documented, not blocking layout)

- Electron main RPC not unified onto Node Adapter
- `setHostPlatform` remains for Desktop renderer bootstrap
- Matching / KeyMap / mappingCreate / mappingChecks / join+preview controllers moved to Application (UI shims + React hooks); residual chrome stays in UI by design
- Authoritative domain semantics migration tracked under [ADR-0056](../../../docs/adr/0056-rust-domain-authority.md) / [`../rust-domain-authority/`](../rust-domain-authority/) — not in this layout change
