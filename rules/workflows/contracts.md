# Workflow — generated contracts

Rust is the authoritative source for wire DTOs and Host command metadata. TypeScript consumes generated output under `packages/contracts/` (`@dwhforge/contracts`). Do not hand-edit generated files to “fix” drift.

## Generate

From repository root:

```bash
npm run types:generate
```

This runs `frontend/scripts/export-ts-types.sh`, which executes (cwd `backend/`):

```bash
cargo run -q -p dwh-pipeline --bin export-ts
cargo run -q -p dwh-host --bin export-ts-host
```

Outputs land in `packages/contracts/` (types + Host API fingerprint constants).

## Verify freshness

```bash
npm run types:check
```

Regenerates into a temp tree and diffs against committed `packages/contracts/` (including fingerprint). Stale contracts fail CI.

## After Rust wire changes

1. Update Rust `#[ts]` / DTO / `register_cmd!` definitions.
2. `npm run types:generate`.
3. Fix Application/UI/CLI compile breaks against new contracts — **without** introducing parallel domain models ([ADR-0056](../../docs/adr/0056-rust-domain-authority.md), [ADR-0057](../../docs/adr/0057-canonical-domain-no-dual-representation.md)).
4. `npm run types:check && npm run typecheck`.
5. Residual manual mappers require an exception-register entry (`docs/technical/zero-manual-domain-mapping-exceptions.md`).

## Related

- [ADR-0029](../../docs/adr/0029-typed-wire-contract.md) typed wire  
- Architecture overview: [`docs/technical/ARCHITECTURE.md`](../../docs/technical/ARCHITECTURE.md)
