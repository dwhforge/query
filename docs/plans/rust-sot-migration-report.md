# Rust Source of Truth — Migration Report

**Branch:** `feature/moving_to_rust`  
**Starting HEAD:** `26cf5637ff6ad5cabd8c155bf5174481a949109e`  
**Report date:** 2026-11-30  
**Status:** Implementation landed in working tree (not yet committed). Acceptance incomplete where noted.

Related: [ADR-0056](../adr/0056-rust-domain-authority.md), [ADR-0029](../adr/0029-typed-wire-contract.md), [Tokio concurrency note](host-concurrency-model-tokio.md), [Matching final audit](rust-domain-authority-matching-final-audit.md).

---

## 1. Architecture delivered

```text
Desktop / CLI
    → Application SDK (async orchestration, CAS, graph evidence cache)
    → TypedInvoker over generated HostCommandMap
    → HostClient / framed JSON-RPC (unchanged wire)
    → Tokio Host (task-per-connection, one heavy scheduler)
    → Rust domain (pipeline / engine)
```

| Layer | Change |
|-------|--------|
| **Command catalog** | `dwh-host/src/command_catalog.rs` — single inventory (name, exec class, lane, request/response TS names, fingerprint) |
| **Generated client** | `packages/contracts/commands.ts` + `TypedInvoker`; `host_api_info` + fingerprint handshake |
| **Transport** | Tokio `main.rs` + `heavy_scheduler.rs`; Preview/Analysis supersede + Mutation FIFO preserved |
| **Query Editing** | `dwh-pipeline/src/query_edit.rs` + Host `query_edit`; TS `operations.ts` deleted |
| **Graph Authority** | Extended `graph_authoring` (edges, basis); `graphEvidence.ts` revision-bound cache; `graphDeps.ts` deleted |
| **Mapping** | Host `mapping_tuple_plan` / `mapping_apply_plan` / `mapping_create_plan` / `mapping_check_gate`; TS tuple/applyPlan deleted |
| **Errors** | `HostError` + `not_found` / `permission_denied`; typed classification preferred over regex |
| **Matching** | Phase 1b retained; final audit removed dead TS auto-accept paths; residual advisory VIOLATIONS documented |

---

## 2. Deleted TypeScript authority

- `packages/application/src/queries/operations.ts` (+ tests)
- `packages/application/src/queries/graphDeps.ts` (+ tests)
- `packages/application/src/mappings/keyMap/tupleMapping.ts` (+ tests)
- `packages/application/src/mappings/keyMap/applyPlan.ts` (+ tests)
- UI shims `app/queryEditing/operations.ts`, `app/keyMap/{tupleMapping,applyPlan}.ts`
- Dead Matching batch auto-accept helpers (see matching audit F-01…F-03)

---

## 3. New / extended Rust modules

| Module | Role |
|--------|------|
| `dwh-host/command_catalog.rs` | RPC catalog + `generate_commands_ts` + API fingerprint |
| `dwh-host/dto.rs` | `GraphProjectArgs`, `HostApiInfo`, `EmptyArgs` |
| `dwh-host/heavy_scheduler.rs` | Tokio heavy lane scheduler |
| `dwh-host/commands/query_edit.rs` | Query edit RPC |
| `dwh-host/commands/mapping.rs` | Mapping domain RPCs |
| `dwh-pipeline/query_edit.rs` | Query mutation domain |
| `dwh-pipeline/graph_authoring.rs` | Edges + basis evidence |
| `dwh-pipeline/mapping_apply.rs` / `mapping_create.rs` | Apply / Create domain |
| `dwh-engine/mapping_tuple_plan.rs` | Tuple plan / overwrite refusal |
| `dwh-host/tests/transport.rs` | Tokio transport regression |
| `dwh-host/tests/perf_sot.rs` | Graph/query_edit size benches |

---

## 4. Client integration

| Client | Status |
|--------|--------|
| **CLI** | Uses Application `query_edit` + `checkHostApiCompat` on startup |
| **Desktop** | Query editing / mapping via Host; **handshake** wired on first bridge RPC (`host_api_info`) |
| **Application** | Headless; no React dependency for domain paths |
| **MCP** | Not implemented (out of scope); Application API is host-agnostic |

---

## 5. Residual gaps (honest)

1. **`invokeDynamic` / untyped catalog entries** — many `bridge.ts` call sites still use stringly invoke for commands whose Args/Result DTOs are not yet fully promoted (`UntypedArgs` / `JsonValue` in `commands.ts`). Tracked as X-024.
2. ~~**Regex error fallback**~~ — closed (X-025): every Host failure carries `HostError.kind`; TS regexes deleted.
3. **Matching residual VIOLATIONS** — advisory Basic suggestion classification / threshold constants still mirrored in TS (F-04…F-07); cannot authorize durable writes. See matching audit.
4. **Mapping Application services** — orchestration remains in TS; domain mutations go through Host. Some large files still contain presentation/orchestration helpers (documented in exceptions).
5. **node-adapter `hostProcess` unit tests** — hang in this environment; not used as a green gate here.
6. **Electron e2e / portable packaged launch** — not executed in this session.
7. **`query_edit` payload size** — still ships full `Project` (incl. Mapping rows) per edit; measured in perf report when available.
8. **Working tree uncommitted** — no migration commit yet.

---

## 6. Verification / performance

See:

- [rust-sot-verification-report.md](rust-sot-verification-report.md)
- [rust-sot-performance-report.md](rust-sot-performance-report.md)
- [rust-domain-authority-matching-final-audit.md](rust-domain-authority-matching-final-audit.md)
