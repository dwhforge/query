# Proposal: Application SDK and Host architecture

## Why

CLI depends on the React `@dwhforge/app` package for Query Editing and types. Application workflows, Host transport, UI, and contracts are coupled so a future MCP Host cannot reuse operations without React or subprocess CLI. Global `setHostPlatform()` prevents isolated application instances.

## In scope

- Extract `@dwhforge/application`, `@dwhforge/contracts`, `@dwhforge/node-adapter`, `@dwhforge/ui`.
- Move Desktop/CLI to `hosts/{desktop,cli}`.
- Root npm workspaces; architecture dependency CI.
- Preserve product behavior, wire/CLI contracts, Host lifecycle, performance envelope.
- ADR-0055 + responsibility matrix; readiness for future MCP (no MCP implementation).

## Out of scope

MCP/browser/HTTP/Docker, Matching algorithm/UI redesign, RPC redesign, product features, full Rust migration of TS invariants (tracked separately under ADR-0056).

## Related

- [ADR-0055](../../../docs/adr/0055-application-sdk-and-hosts.md)
- [Responsibility matrix](../../../docs/technical/application-sdk-responsibility-matrix.md)
- Supersedes TS layout portions of [ADR-0054](../../../docs/adr/0054-repository-layout.md)
- Domain authority (post-extraction): [ADR-0056](../../../docs/adr/0056-rust-domain-authority.md) → [`../rust-domain-authority/`](../rust-domain-authority/)
