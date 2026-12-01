# Workflow — verification

Use the exact commands below. Prefer the lightest set that covers the change class in [`../policy.yaml`](../policy.yaml).

## Documentation / governance

```bash
npm run test:docs
npm run test:architecture
```

`npm run test:docs` (`frontend/scripts/test-ux-docs.mjs`) is **read-only**: it fails on broken relative links, missing local images, ADR/OpenSpec targets, forbidden docs dirs, and docs index consistency. It does not rewrite files.

Optional remote HEAD checks: `DWH_CHECK_REMOTE_LINKS=1 npm run test:docs`.

## Generated contracts

```bash
npm run types:check
npm run typecheck
```

## Routine product gates (local)

```bash
npm run test:architecture
npm run typecheck
npm run types:check
npm run test:unit
npm run cli:test
npm run build
```

Rust unit tests (when touching `backend/`):

```bash
(cd backend && cargo test -q)
```

## Heavier gates (when Desktop/tooling paths change)

```bash
npm run test:component          # Playwright component suites
npm run test:e2e:electron       # full Electron E2E
npm run test:dist-independence  # Desktop vs CLI artifact isolation
npm run opencode:test           # OpenCode adapter
```

Do not report these as passed unless executed.

## Distinguishing doc checks from product acceptance

| Level | When | Commands |
|-------|------|----------|
| Docs | Markdown / rules / comment-path fixes | `test-ux-docs.mjs`, `test:architecture` |
| Contracts | Rust DTO / registry edits | `types:check`, `typecheck` |
| Product | Domain, persistence, Host, packaging | unit + cli + build (+ rust tests / e2e as scoped) |

## Ownership map

See [`infra/README.md`](../../infra/README.md) for which script trees own build, packaging, CI, and developer utilities.
