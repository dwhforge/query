# Tasks: Application SDK

Baseline: `abfe796d254bcdde4992542fe1cb95699f15d221`

## 1. Audit + ADR

- [x] Responsibility matrix (`docs/plans/application-sdk-responsibility-matrix.md`)
- [x] ADR-0055 Accepted
- [x] OpenSpec change scaffold
- [x] Note ADR-0054 TS layout superseded

## 2. Contracts + Application

- [ ] Move generated contracts → `packages/contracts`
- [ ] Create `@dwhforge/application` with queries/matching/mappings/projects/diagnostics/ports
- [ ] HostClient port; migrate invoke-only call sites off global where practical
- [ ] Application unit tests (existing + isolation)

## 3. Node Adapter

- [ ] Extract LocalHost → `@dwhforge/node-adapter`
- [ ] CLI uses adapter; explicit `DWHQ_HOST_BIN`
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
