# Proposal: Rust domain authority

## Why

ADR-0055 extracted reusable TypeScript packages and hosts, but many authoritative domain rules still live in Application (and some remain in UI/CLI). Dual implementations risk Desktop/CLI/MCP divergence and unsafe mutation paths. Opaque wire aliases weaken static guarantees. [ADR-0056](../../../docs/adr/0056-rust-domain-authority.md) assigns domain semantics to Rust; this change tracks the migration without restructuring packages/hosts.

## In scope

- Stabilize HostClient decoded-payload semantics and strongly typed contracts for known opaque families (Phase 0).
- Migrate domain rules by vertical capability, reusing existing Rust (`dwh-pipeline` / `dwh-engine` / `dwh-host`) — no new crate, no new process/RPC layer.
- Prefer coarse typed domain commands; preserve draft vs executable vs durable validity; editor responsiveness (no per-keystroke synchronous domain RPC).
- Route Desktop and CLI through the same domain commands where relevant; close UI/CLI bypasses that enforce domain rules locally.
- Parity tests during temporary dual implementations; remove superseded TS authority when cut over.
- Update AGENTS.md / architecture gates for ownership rules.

## Out of scope

- Repository restructure or package/host layout changes (ADR-0055 stands).
- Wholesale TypeScript→Rust rewrite; mechanical port of every Application file.
- MCP/browser/HTTP/Docker hosts; new product features; Matching algorithm redesign.
- General remote RPC escape hatch; stateful Rust editing session unless measured evidence later justifies it.

## Related

- [ADR-0056](../../../docs/adr/0056-rust-domain-authority.md) (Accepted) — ownership decision
- [ADR-0055](../../../docs/adr/0055-application-sdk-and-hosts.md) — packages/hosts (layout remains; domain authority superseded)
- [Audit + migration plan](../../../docs/plans/rust-domain-migration-audit.md)
- ADR-0029 typed wire; ADR-0032 UI/Host; ADR-0047 demo write boundary

## Review order

proposal → specs → design → tasks. Do not implement runtime slices until the validated plan in the audit/design is reviewed.
