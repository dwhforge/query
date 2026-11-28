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
- [ ] Move queryEditing + dependency cluster into application; shims at old paths
- [ ] HostClient port wired through matching/bridge call sites
- [ ] Application unit tests (existing + isolation)

## 3. Node Adapter

- [x] Scaffold `@dwhforge/node-adapter` (`HostProcess` / LocalHost)
- [ ] CLI uses adapter; drop in-tree host.ts
- [ ] Document Electron duplication if not unified

## 4. UI + Hosts + root npm

- [ ] `packages/ui` from `frontend/app`
- [ ] `hosts/desktop`, `hosts/cli`
- [ ] Root workspaces + single lockfile
- [ ] CLI depends on application+adapter+contracts only

## 5. Infra

- [ ] Architecture dependency CI
- [ ] Update paths: CI, Vite, Electron, portable, Playwright, OpenCode, scripts, docs, AGENTS.md
- [ ] Artifact independence preserved

## 6. Acceptance

- [ ] Full verification gates
- [ ] Cross-host semantic equivalence tests
- [ ] Instance isolation test
- [ ] Performance before/after report
- [ ] Final delivery report
- [ ] Merge delta into `openspec/specs/application-sdk/spec.md` when done
