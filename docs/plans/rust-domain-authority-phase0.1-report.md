# Phase 0.1 report — Strong contract integration

| Field | Value |
|-------|--------|
| Branch | `feature/moving_to_rust` |
| Reviewed HEAD (start) | `db7ebf03103eb14eb2b9ce45278b261150b94410` |
| ADR | [0056](../adr/0056-rust-domain-authority.md) |
| OpenSpec | [`openspec/changes/rust-domain-authority/`](../../openspec/changes/rust-domain-authority/) |
| Baselines JSON | [`rust-domain-authority-phase0.1-baseline.json`](rust-domain-authority-phase0.1-baseline.json) |

## Delivered

### Unchecked model→wire assertions removed

- Added `packages/application/src/wire/toWire.ts` with explicit converters and typed builders:
  - `toWireProject`, `toWireKeyMapDef`, `toWireKeyMapEntry`, `toWireKeyMapDirtyDelta`, `toWirePgImportRegistry`, `toWireWorkspace`, `toWireTransformationStep`, …
  - `saveProjectArgs` → `SaveProjectArgs`
  - `keyMapWhArgs` → `KeyMapWhArgs`
- `createHostOperations` save/preview/describe/join paths convert Application drafts to wire before invoke.
- UI `bridge.ts` `saveProject` / `writeKeyMap` / `readKeyMap` use the builders — **no** `as SaveProjectArgs["project"]` / `as KeyMapWhArgs["keyMap"]`.
- Application draft models remain draft-friendly (optional legacy fields, empty JOIN ON). Wire fills only Rust serde-default equivalents (`storage: seed`, `from_column: "from"`, `path_kind: absolute`, etc.).
- Generated contracts were **not** weakened.

### Cross-language compatibility

- Shared fixtures: `packages/contracts/fixtures/wire-contract-phase0.1/*`
- Rust: `wire_contract_shared_fixtures.rs` (+ existing Phase 0 fixtures)
- TypeScript: `sharedFixtures.test.ts`, `toWire.test.ts`
- Negative compile: `packages/application/src/wire/contractNegative.ts` (`@ts-expect-error` cases for incomplete Project / KeyMapDef / SaveProjectArgs / KeyMapWhArgs)

### Regression (this session)

| Gate | Result |
|------|--------|
| `npm run typecheck` | OK |
| `npm run test:unit` | OK |
| `npm run types:check` | OK |
| `cargo test -p dwh-host --test wire_contract_*` | OK (10 tests) |
| `npm run test:architecture` | OK |
| `npm run host:build` | OK (release) |
| `npm run cli:test` | OK (1 pass, rebuilt CLI + host) |
| `npm run build` (desktop) | OK → `dist/desktop/` |
| `npm run test:e2e:electron` | **Blocker** — script rebuilds host then runs `npm run build` in a context that reports `Missing script: "build"` (does not execute Playwright suite). Desktop production build above succeeded separately. |
| `npm run test:portable` | **Not re-run** — prior portable debt remains |

### Migration baselines (usable)

Captured via `node frontend/scripts/phase0-migration-baseline.mjs` → JSON file.

| Measurement | Result (this machine) |
|-------------|------------------------|
| Query Editing derive / empty-ON join | ~0.009 ms median (n=50) |
| KeyMap validate 100 entries | ~0.064 ms median |
| KeyMap / Project → wire | ~0.006–0.014 ms median |
| `save_project` Application→wire JSON | 7291 bytes (synthetic 100-entry map) |
| Matching commit FakeHost D10/B50 | 11 RPCs, ~26 KiB |
| Matching commit FakeHost D100/B200 | 101 RPCs, ~0.95 MiB |
| Matching commit FakeHost D1000/B500 | 1001 RPCs, ~23 MiB |

**Still pending (called out in JSON notes):** HostProcess wall timings for KeyMap warehouse save and Matching Commit against a live rebuilt host fixture; Query Preview / JOIN diagnostics Host RPC byte pairing.

## Status corrections (Phase 0 over-claims)

See updated OpenSpec `tasks.md` and Phase 0 report: RPC wrapper consolidation beyond HostClient/`createInvoker`/typed save+keymap builders remains **partial** (bridge still has a large command surface; Electron main ≠ Node Adapter). Portable Electron acceptance remains a **blocker**. Methodology-only baselines from Phase 0 are superseded by this Phase 0.1 JSON where measurements exist.

## Commits

| SHA | Summary |
|-----|---------|
| `b45ea31` | feat: convert Application drafts to typed wire contracts |
| `f1f523b` | test: add shared wire fixtures and Phase 0.1 baselines |
| Tip | `f1f523b` |

## Out of scope (honored)

No domain migration, no repo restructure, no new runtime layers, no MCP/Docker, no broad SDK refactor.
