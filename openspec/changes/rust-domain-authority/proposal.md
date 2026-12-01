# Proposal: Rust domain authority

## Why

ADR-0055 extracted reusable TypeScript packages and hosts, but many authoritative domain rules still live in Application (and some remain in UI/CLI). Dual implementations risk Desktop/CLI/MCP divergence and unsafe mutation paths. Opaque wire aliases weaken static guarantees. [ADR-0056](../../../docs/adr/0056-rust-domain-authority.md) assigns domain semantics to Rust; this change tracks the migration without restructuring packages/hosts.

## In scope

- Stabilize HostClient decoded-payload semantics and strongly typed contracts (Phase 0 / 0.1).
- **Zero manual domain model mapping:** maximize ts-rs; Application/UI/CLI consume generated contracts directly; eliminate parallel TS IR and converters for equivalent models ([audit](../../../docs/technical/zero-manual-domain-mapping-audit.md)).
- Migrate domain rules by vertical capability **after** the model-boundary audit is accepted — reusing existing Rust crates; no new crate/process/RPC layer.
- Prefer coarse typed domain commands; preserve draft vs executable vs durable validity; editor responsiveness.
- Route Desktop and CLI through the same domain commands; close UI/CLI sole-authority bypasses.
- Update AGENTS.md / architecture gates for ownership and zero-mapping rules.

## Out of scope

- Repository restructure or package/host layout changes (ADR-0055 stands).
- Wholesale TypeScript→Rust rewrite; mechanical port of every Application file.
- New code-generation framework without a proven ts-rs limitation.
- MCP/browser/HTTP/Docker hosts; new product features; Matching algorithm redesign.
- General remote RPC escape hatch; stateful Rust editing session unless measured evidence later justifies it.
- Phase 1b Matching domain ownership (until Phase 1a closes).

## Canonical models (ADR-0057)

Phase 1a KeyMap: runtime and generated contracts are tuple-canonical only. Dual scalars and `*Eff` helpers are removed. **No automatic project document migration:** only CURRENT `format_version` (6) is loadable; missing, older, and newer documents are refused as unsupported (ADR-0057; ADR-0030 migration chain removed). `prepare_project_document` validates the version and applies ADR-0033 strip only. Write-policy: `PgImportRegistry` gates **imported** Source maps only (full binding identity); manual KeyMapBindWizard binds remain eligible. SCD resulting-state and concurrency gates remain in force.

## Related

- [ADR-0056](../../../docs/adr/0056-rust-domain-authority.md) (Accepted) — ownership + zero manual mapping
- [ADR-0055](../../../docs/adr/0055-application-sdk-and-hosts.md) — packages/hosts
- [Domain migration audit](../../../docs/technical/rust-domain-migration-audit.md)
- [Zero manual mapping audit](../../../docs/technical/zero-manual-domain-mapping-audit.md) / [exceptions](../../../docs/technical/zero-manual-domain-mapping-exceptions.md); open residuals: [`matching-authority-residuals`](../../../docs/plans/matching-authority-residuals.md)
- ADR-0029 typed wire; ADR-0032 UI/Host; ADR-0047 demo write boundary

## Review order

proposal → specs → design → tasks. Model-boundary audit before Phase Z1 (Wire-as-document) or Phase 1 domain slices.
