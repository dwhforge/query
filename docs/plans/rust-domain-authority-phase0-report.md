# Phase 0 implementation report — Rust domain authority

| Field | Value |
|-------|--------|
| Branch | `feature/moving_to_rust` |
| Architecture review HEAD | `9b58af157ae03ecf024b0ba5725a0096a7f94657` |
| Baseline doc | [`rust-domain-authority-phase0-baseline.md`](rust-domain-authority-phase0-baseline.md) |
| ADR | [0056](../adr/0056-rust-domain-authority.md) |
| OpenSpec | [`openspec/changes/rust-domain-authority/`](../../openspec/changes/rust-domain-authority/) |

## What shipped

1. **OpenSpec clarifications** — state ownership (snapshot editing preserved), strong typing for new domain RPCs, matching batch efficiency constraints, temporary TS duplication rules, Application SDK debt carry-forward, performance baseline requirements.
2. **Baseline capture** — gates + CLI warm median recorded before HostClient/contract runtime edits.
3. **HostClient decoded-payload semantics** — `HostClient.invoke` / `createInvoker` return decoded payloads; `unpackInvokeReply` is adapter-only and no longer treats domain `{ok,log}` as envelopes; UI `activeHostClient` unwraps Electron envelopes once.
4. **Strong contracts** — ts-rs exports for `Project`, `KeyMapDef`, `KeyMapEntry`, `KeyMapDirtyDelta` (+ baseline), `PgImportRegistry` and transitive wire deps; `opaqueWire.ts` removed; deprecated `Wire*` aliases re-export real types.
5. **RPC consolidation (low-risk)** — bridge routes through decoded `HostClient`; Application `createInvoker` is the headless path; no domain policy in transport.
6. **Serde fixtures** — `backend/crates/dwh-host/tests/wire_contract_fixtures.rs` (`wire-contract-phase0-v1`): ObjectTarget local/external, `root_path` skip, dirty-delta camelCase, TransformationStep tag/payload.

## Gates (post-edit)

| Gate | Result |
|------|--------|
| `npm run test:architecture` | OK |
| `npm run typecheck` | OK |
| `npm run test:unit` | OK (includes new `createInvoker.test.ts`, updated `hostRpc.test.ts`) |
| `npm run types:check` | OK (freshness) |
| `cargo test -p dwh-host --test wire_contract_fixtures` | OK (5 tests) |
| `npm run cli:test` / Electron e2e / `test:portable` | **Not re-run** — documented Application SDK debt / blocker for full portable Electron acceptance |

## Paired measurements vs baseline

| Metric | Baseline (`9b58af1`) | Phase 0 final (this tip) |
|--------|----------------------|---------------------------|
| Architecture | ~191 ms OK | OK (same gate) |
| Typecheck | ~17.0 s OK | OK |
| Unit | ~4.0 s OK | OK (~createInvoker + hostRpc extras) |
| CLI `--help` warm median | 36 ms | Not re-bundled this session (no CLI code change expected) |
| Preview / JOIN / Matching Commit / Mapping Save RPC bytes | Methodology recorded; HostProcess fixture timings deferred to next slice with rebuilt host | Same — no Host RPC shape change for those commands in Phase 0 |

Phase 0 did not change Matching Commit or Mapping Save Host command shapes; RPC count/byte pairing for those scenarios remains the baseline methodology for Phase 1 benches.

## Application SDK debt status

| Item | Status |
|------|--------|
| HostClient decoded-payload | **Done** |
| Strong contract restoration | **Done** |
| RPC wrapper consolidation | **Done** (low-risk bridge + createInvoker); Electron main ↔ HostProcess unify still deferred |
| Node Adapter lifecycle | Documented; decoded-payload comment; no lifecycle regression intended |
| Portable Electron | **Blocker / debt** — not executed this session |
| Outstanding regression | Architecture + typecheck + unit + types freshness + wire fixtures run; CLI/e2e/portable outstanding |

## Limitations

- Application hand-written models remain looser than generated wire types; bridge casts at Host boundary.
- ts-rs still warns on some `skip_serializing_if` parse failures (optional fields still emitted with `?` via explicit `#[ts(optional)]` where added).
- Map fields generate as `{ [key in string]?: … }` rather than strict `Record<string, string>`.
- No negative TypeScript compile package beyond `types:check` freshness.
- Electron main transport duplication unchanged (see electron adapter note).

## Commits

| SHA | Summary |
|-----|---------|
| `b547670` | docs: review clarifications + Phase 0 baseline |
| `9208a48` | fix: HostClient decoded payloads |
| `9fa5904` | feat: strong ts-rs contracts for opaque wire families |
| Tip | `9fa5904` (Phase 0 complete on branch; this report may land as a follow-up docs commit) |

## Phase 1 authorization

Phase 1 architecture remains approved. Implement only as **individually reviewable vertical slices** after this Phase 0 report is accepted. Do not start Phase 2.
