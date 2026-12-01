# ADR-0056 — Rust domain authority and TypeScript application orchestration

**Status:** Accepted (2026-11-28)  
**Baseline:** `feature/moving_to_rust` @ `bf7d018e9c8b016328ff58083e710e68bc8f2377` (same tree as `feature/application-sdk` @ that SHA)  
**Related:** ADR-0055 (Application SDK and Hosts), ADR-0029 (typed wire contracts), ADR-0032 (UI/Host decomposition), ADR-0036 (query-backed mapping dependencies), ADR-0044 (Matching), ADR-0047 (demo write restrictions).  
**OpenSpec:** [`openspec/changes/rust-domain-authority/`](../../openspec/changes/rust-domain-authority/)  
**Domain migration audit:** [`docs/technical/rust-domain-migration-audit.md`](../technical/rust-domain-migration-audit.md)  
**Zero manual mapping audit:** [`docs/technical/zero-manual-domain-mapping-audit.md`](../technical/zero-manual-domain-mapping-audit.md) (supersedes Phase 0.1 “retain converters” posture for equivalent models)

## Context

The repository now distinguishes reusable TypeScript packages from executable hosts. Extraction into `packages/application` exposed domain rules that historically lived in the UI. Rust already owns the persisted pipeline model, query execution, matching computation and many mapping and matching validation rules. Keeping independently authoritative implementations in both languages risks divergence, inconsistent CLI/Desktop/MCP behavior and unsafe mutation paths. The current opaque wire aliases also weaken static guarantees at the boundary.

## Decision

Logic placement is determined by architectural responsibility, not function size, language convenience, computational expense or RPC granularity. Rust is the authoritative implementation of DWHQuery domain semantics, including small pure functions. TypeScript owns application orchestration, interoperability and interface adaptation; React owns presentation and user interaction. Transport boundaries expose cohesive operations, not every internal function.

| Responsibility | Owner |
|---|---|
| Domain models, identity, validation, state-transition legality, graph mutations, mapping semantics, matching decision eligibility and semantic metrics | Rust |
| Computation, execution, transactional persistence, authoritative concurrency checks | Rust |
| Application sequencing, context composition, external integrations, cancellation orchestration | TypeScript Application SDK |
| Transport, process lifecycle, protocol adaptation | Host / Node adapter |
| User interaction, draft controls, tabs, layout, presentation and formatting | UI |
| Authentication, authorization and exposure policies | Interface/application boundary, enforced at relevant trusted execution boundaries |

The existing packages/hosts layout remains. `dwh-pipeline` owns portable pipeline/project domain rules; `dwh-engine` owns execution-dependent rules, matching and data operations; `dwh-host` exposes typed commands and coordinates backend capabilities. Reuse existing crates; no new crate is required by this decision. Do not put reusable domain rules into RPC handlers merely to relocate them from TypeScript.

## Authority and local editing

A UI draft may be incomplete: e.g. a JOIN with no chosen keys. Distinguish draft validity, executable validity and durable mutation validity. Rust defines these distinctions; do not require a draft to pass compilation on every keystroke. TypeScript may stage local edits, present provisional feedback and cache derived projections. Such feedback must not be an independent authoritative business-rule implementation. Existing local checks may remain temporarily during migration, with explicit parity tests, limited scope and a removal or non-authoritative designation. A stale or malformed proposal must not bypass authoritative Rust validation by entering through CLI, MCP or raw Host RPC. Preserve unrelated broken-query isolation in focused preview.

Domain revisions and conflict decisions are Rust-owned; UI request-generation counters and cancellation tokens remain application concerns. A definition fingerprint is not proof of immutable external data. Never claim same-data comparability without verified acquisition evidence.

## RPC and runtime

Prefer coarse, typed domain commands. A command can invoke many private domain functions. Avoid synchronous RPC on each keystroke, per-row calls, sending full candidate registries repeatedly or repeatedly transferring a complete project when a patch suffices. Use existing snapshot ownership unless measured evidence justifies a stateful Rust editing session. Consider batching, debouncing, compact deltas, explicit revision checks and cached projections. No new server, process, network hop or serialization layer is implied by this ADR. Do not add a general remote RPC escape hatch. Future MCP uses Streamable HTTP and the Application SDK, not CLI subprocesses.

HostClient returns decoded application payloads; concrete transport adapters unwrap envelopes and preserve structured errors. Payloads containing `ok` are not transport envelopes. Application services take explicit context and dependencies; no mutable global client for headless callers.

## Contracts

Rust is authoritative for known wire representations. Extend existing **ts-rs** generation (`10.x` + `serde-compat` in this repo) and verify against Serde. Maximize automatic generation for domain models, nested structures, enums/unions, request/response DTOs, domain results, structured errors, optional/nullable fields and transitive exports. Prefer Rust-side `#[ts(…)]` annotations and precise **directional DTOs** over handwritten TypeScript equivalents. Do not introduce a new code-generation framework without a demonstrated ts-rs limitation. Contracts must not depend on Application or UI.

### Zero manual domain model mapping

TypeScript consumers (Application, UI, CLI, future MCP) SHALL use Rust-generated contracts **directly** wherever structures are semantically equivalent. Do not maintain independently defined TypeScript copies of Rust domain models. Do not introduce manual conversion layers merely to accommodate historical TypeScript definitions.

**Target:** `Rust domain models → generated contracts → direct TypeScript consumption.`

Incomplete editor state may use derived `Partial`/form-local types or Rust-generated draft/input contracts — not a second full IR hierarchy. Presentation, workflow, selection, cancellation and external-integration models remain legitimate in TypeScript when they **compose** generated contracts and do not redefine authoritative DWHQuery domain semantics.

Any remaining domain mapper requires an exception analysis (location, semantic difference, generation limitation, domain ownership, alternative, runtime cost, recommendation, acceptance tests). Conversions that perform normalization, canonicalization, identity allocation, validation, migration or authoritative state transitions must be evaluated for **move into Rust**, not retained solely because they live in TypeScript today. Modules such as Application `wire/toWire.ts` are **not** assumed permanent; the architectural target is their elimination for equivalent models.

**Wire-as-document (Z1):** TypeScript editable snapshots use generated contracts directly. Do not relocate Rust serde defaults into many TypeScript constructors — export constants/default fixtures through existing `export-ts` bins and/or directional inbound DTOs, consumed locally without extra RPCs. Do not hand-mirror `PROJECT_FORMAT_VERSION` or other Rust-owned constants. Eliminate TypeScript `migrateProject` as an independent domain migration. Session **containers** may stay in TypeScript; embedded domain plans, decisions, candidates, revisions, outcomes and receipts use generated definitions. Rust owns domain identity semantics; client-proposed ids are allowed where the contract supports them (no UUID-only RPC). Pure helpers are not permanently TypeScript-owned by size or convenience. Investigate a generated command→request/response registry via existing export infrastructure (not a second manual registry or new codegen framework).

**Priorities:** (1) correct domain model, (2) Rust as single source of truth, (3) maximum automatic generation, (4) simple unambiguous serialization, (5) zero manual mapping, (6) performance. Do **not** preserve historical wire shapes, custom serializers, optionality quirks, or legacy TypeScript models when they block those priorities. Prefer natural Rust/Serde that maximizes ts-rs. When persisted documents must change, use an explicit versioned Rust migration into the new canonical form — not permanent dual representations on runtime/generated types ([ADR-0057](0057-canonical-domain-no-dual-representation.md)). Internal RPC/TS contracts may change when all consumers update together. There are no real customer projects yet; legacy compatibility is not a constraint. Static types do not replace runtime validation at untrusted boundaries. Do not weaken known structured contracts to `unknown`, `any` or unchecked generic objects. Typed contracts describe structure; Rust defines draft, executable and durable validity — do not invent a parallel IR merely because a structurally valid document is not yet executable.

## Migration policy

Audit at operation level. Reuse existing Rust functions where semantics match; reconcile differences before deleting TypeScript code. Prioritize correctness and shared authoritative rules before broad moves. Migrate by vertical capability, preserving behavior and tests. Keep storage-specific guarantees (seed, source, query, ref, SCD) distinct; do not turn planning into implicit publication. Preserve CLI security opt-ins and desktop IPC isolation. Do not introduce new product features or restructure directories.

## Acceptance criteria

- Each migrated domain rule has one authoritative implementation and tests at that owner.
- Actual Desktop and CLI paths use the same domain commands when relevant; direct Host callers cannot bypass domain invariants.
- Draft behavior, persistence, revision and error semantics remain compatible.
- Generated known contracts are strongly typed and CI verifies freshness and representative Rust/TS serialized fixtures.
- Architecture gates check actual imports and prevent reverse dependencies.
- Paired baseline/final measurements cover RPC counts and bytes, startup, preview, JOIN, matching, mapping save, latency and memory; regressions investigated.
- Existing Rust, TS, UI, CLI, OpenCode and Electron acceptance gates pass or documented blockers prevent acceptance. Portable test launches actual packaged Electron outside source tree and checks a real query.

## Consequences

Application SDK becomes thinner over time; it remains useful as reusable orchestration and interoperability. Rust domain code grows where ownership requires it, not as a blanket TypeScript rewrite. Temporary dual implementations must have explicit scope and exit conditions. This decision supersedes ADR-0055 only where it assigns authoritative domain semantics to TypeScript; package layout and host composition remain valid.
