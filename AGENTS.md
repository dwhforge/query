# Agent instructions — DWHForge Query

Tool-independent policy: **[`rules/`](rules/)** (`policy.yaml`, `workflows/`). This file is a router, not a second policy.

## Layout

| Area | Path | ADR |
|------|------|-----|
| Rust workspace | `backend/` → `target/` | ADR-0054 |
| Application / UI / contracts / node-adapter | `packages/{application,ui,contracts,node-adapter}/` | ADR-0055 |
| Desktop / CLI hosts | `hosts/{desktop,cli}/` | ADR-0055 |
| Domain authority | `backend/crates/{dwh-pipeline,dwh-engine,dwh-host}/` | **ADR-0056** |
| Infra | `infra/` | ADR-0054 |
| Docs | `docs/{adr,technical,plans,methodology}/` | [`docs/documentation-policy.md`](docs/documentation-policy.md) |
| OpenCode | `integrations/opencode/` | ADR-0053 |

Commands: root `npm ci` / `npm run …`. Rust: `(cd backend && cargo …)` or `node frontend/scripts/cargo-in-backend.mjs …`.

## Non-negotiable constraints

1. **Rust domain authority (ADR-0056)** — domain models, validation, graph/mapping/matching legality, semantic metrics, persistence, concurrency live in Rust. Application sequences; UI presents; hosts adapt transport. Do not duplicate domain rules in TS.
2. **No parallel domain models** — consume `@dwhforge/contracts` (ts-rs) directly. Residual mappers need [`docs/technical/zero-manual-domain-mapping-exceptions.md`](docs/technical/zero-manual-domain-mapping-exceptions.md).
3. **Canonical models (ADR-0057)** — one clean shape; remove obsolete fields rather than dual representations. **No automatic project migration** — only current `format_version` (6); refuse others.
4. **Application SDK independence** — Application must not depend on UI/Electron; CLI must not depend on UI (`npm run test:architecture`).
5. **OpenSpec** — behavior change → `openspec/changes/<id>/` (proposal → specs → design → tasks). Done = merged into `openspec/specs/`.
6. **Security / data safety** — never log secrets/DSN; never send preview rows to an LLM; quote paths/idents; local-trust Host only.
7. **Do not move** `backend/`, `packages/`, or `hosts/` without an Accepted ADR amendment. Do not invent MCP/Portal/Compare integrations.

ADR-0056 supersedes ADR-0055 **only** where Application was treated as domain-authoritative; package/host layout from ADR-0055 remains. ADR-0055 supersedes ADR-0054 npm shape; Rust/`target/` rules from ADR-0054 remain.

## Where to look

| Need | Go to |
|------|-------|
| Change class + verification commands | [`rules/policy.yaml`](rules/policy.yaml), [`rules/workflows/verification.md`](rules/workflows/verification.md) |
| Contract generation | [`rules/workflows/contracts.md`](rules/workflows/contracts.md) |
| Architecture narrative | [`docs/technical/ARCHITECTURE.md`](docs/technical/ARCHITECTURE.md) |
| Host concurrency | [`docs/technical/host-concurrency-model-tokio.md`](docs/technical/host-concurrency-model-tokio.md) |
| Decisions | [`docs/adr/`](docs/adr/) |
| Open work | [`docs/plans/`](docs/plans/) |
| Infra ownership | [`infra/README.md`](infra/README.md) |

Cursor adapter: [`.cursor/rules/adr-openspec.mdc`](.cursor/rules/adr-openspec.mdc) — thin pointer to `rules/` + ADR/OpenSpec.

### Active OpenSpec (start here)

- [`rust-domain-authority`](openspec/changes/rust-domain-authority/) — ADR-0056; residuals [`docs/plans/matching-authority-residuals.md`](docs/plans/matching-authority-residuals.md)
- [`application-sdk`](openspec/changes/application-sdk/) — ADR-0055
- [`unified-matching-workspace`](openspec/changes/unified-matching-workspace/) — ADR-0051 (residual acceptance)

Merged capability index: [`openspec/README.md`](openspec/README.md).
