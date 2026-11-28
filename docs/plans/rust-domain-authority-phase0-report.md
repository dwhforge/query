# Phase 0 implementation report — Rust domain authority

| Field | Value |
|-------|--------|
| Branch | `feature/moving_to_rust` |
| Architecture review HEAD | `9b58af157ae03ecf024b0ba5725a0096a7f94657` |
| Baseline doc | [`rust-domain-authority-phase0-baseline.md`](rust-domain-authority-phase0-baseline.md) |
| Follow-on | Phase 0.1 strong contract integration — [`rust-domain-authority-phase0.1-report.md`](rust-domain-authority-phase0.1-report.md) |
| ADR | [0056](../adr/0056-rust-domain-authority.md) |
| OpenSpec | [`openspec/changes/rust-domain-authority/`](../../openspec/changes/rust-domain-authority/) |

## What shipped (Phase 0)

1. **OpenSpec clarifications** — state ownership, strong typing, matching batch efficiency, TS duplication rules, Application SDK debt carry-forward, performance baseline requirements.
2. **Gate baseline capture** — architecture/typecheck/unit + CLI `--help` warm median before HostClient/contract edits.
3. **HostClient decoded-payload semantics** — decoded payloads; domain `{ok,log}` not treated as envelopes.
4. **Strong contract generation** — ts-rs exports for the five opaque families; `opaqueWire.ts` removed.
5. **Partial RPC path cleanup** — `createInvoker` + UI `activeHostClient` unwrap; **not** full bridge/command-surface consolidation.
6. **Serde fixtures (Phase 0)** — `wire_contract_fixtures.rs`.

## Status corrections (post Phase 0.1 review)

| Earlier claim | Corrected status |
|---------------|------------------|
| RPC wrapper consolidation **Done** | **Partial** — HostClient/`createInvoker`/typed save+keymap builders (0.1). Large UI `bridge.ts` command surface and Electron main ↔ Node Adapter unify remain for Phase 1/2 slices. |
| Strong contracts complete end-to-end | **Generation Done** in Phase 0; **integration** (converters, no unchecked casts, shared fixtures, negative compile) in **Phase 0.1**. |
| Migration baselines with RPC counts/bytes | Phase 0 was **methodology + gate timings only**. **Usable measurements** in Phase 0.1 JSON; HostProcess KeyMap save / Matching / Preview timings still **pending**. |
| Portable Electron / CLI / e2e | Phase 0: not re-run. Phase 0.1: CLI OK; Electron e2e script **blocker** (`Missing script: "build"`); portable still **not re-run**. |
| Bridge casts at Host boundary | Phase 0 limitation; **removed for Project/KeyMapWh** in Phase 0.1 via `toWire*` / builders. |

## Gates

See Phase 0.1 report for the latest regression matrix after contract integration.

## Commits (Phase 0)

| SHA | Summary |
|-----|---------|
| `b547670` | docs: review clarifications + Phase 0 baseline |
| `9208a48` | fix: HostClient decoded payloads |
| `9fa5904` | feat: strong ts-rs contracts for opaque wire families |
| `db7ebf0` | docs: record Phase 0 commit identifiers |

## Phase 1 authorization

Phase 1 architecture remains approved. Proceed only as individually reviewable vertical slices after Phase 0.1 acceptance. Do not start Phase 2.
