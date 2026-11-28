# Tasks: Application SDK

Baseline: `abfe796d254bcdde4992542fe1cb95699f15d221`

## 1. Audit + ADR

- [x] Responsibility matrix (`docs/plans/application-sdk-responsibility-matrix.md`)
- [x] ADR-0055 Accepted
- [x] OpenSpec change scaffold
- [x] Note ADR-0054 TS layout superseded

## 2. Contracts + Application

- [x] Move generated contracts → `packages/contracts`
- [x] Create `@dwhforge/application` scaffold (ports/HostClient; modules pending cluster move)
- [x] Move queryEditing + dependency cluster into application; shims at old paths
- [ ] HostClient port wired through matching/bridge call sites (compat shim retained)
- [x] Application unit tests (existing + isolation + cross-host equivalence)

## 3. Node Adapter

- [x] Scaffold `@dwhforge/node-adapter` (`HostProcess` / LocalHost)
- [x] CLI uses adapter; drop in-tree host.ts
- [x] Document Electron duplication if not unified (`docs/plans/application-sdk-electron-adapter-note.md`)

## 4. UI + Hosts + root npm

- [x] `packages/ui` from `frontend/app`
- [x] `hosts/desktop`, `hosts/cli`
- [x] Root workspaces + single lockfile
- [x] CLI depends on application+adapter+contracts only

## 5. Infra

- [x] Architecture dependency CI
- [x] Update paths: CI, Vite, Electron, portable, Playwright, OpenCode, scripts, docs, AGENTS.md
- [ ] Artifact independence preserved (script updated; re-run on CI)

## 6. Acceptance

- [x] Core verification gates (typecheck, unit, architecture, CLI contract, desktop build)
- [x] Cross-host semantic equivalence tests
- [x] Instance isolation test
- [x] Performance snapshot + methodology in delivery report (paired baseline rebuild recommended on CI)
- [x] Final delivery report (`docs/plans/application-sdk-delivery-report.md`)
- [ ] Merge delta into `openspec/specs/application-sdk/spec.md` when change fully accepted
- [ ] Electron e2e / portable / OpenCode full gates on clean CI
