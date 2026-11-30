# Rust SoT — Performance Report

**Date:** 2026-11-30  
**Harness:** `cargo test -p dwh-host --release --test perf_sot -- --ignored --nocapture --test-threads=1`  
**Env:** `DWH_PERF_SIZES=100,1000,10000` `DWH_PERF_RUNS=5` `DWH_PERF_OUT=/tmp/perf-sot.json`  
**Hardware:** Linux 6.8.0-88-generic x86_64, 16 CPUs, 38 GiB RAM (≈20 GiB available)  
**Binary:** release `dwh-host` / Rust 1.98.0  

Layers (one cohesive RPC each — no multi-round graph walks):

| Layer | Meaning |
|-------|---------|
| **compute** | Typed domain only (`project_graph_with_basis` / `query_edit`) |
| **dispatch** | `HostState::dispatch` (JSON Value decode + compute + encode) |
| **wire** | Request bytes → parse → dispatch → response string (excludes socket/IPC) |

---

## Summary table (p50 / p95 ms)

Selected rows from 48 measured combinations. Full JSON: `/tmp/perf-sot.json` (session artifact).

| command | shape | n | variant/op | req B | resp B | compute p50 | compute p95 | wire p50 | wire p95 |
|---------|-------|---|------------|------:|-------:|------------:|------------:|---------:|---------:|
| graph_project | chain | 100 | full | 8.7k | 18k | 0.23 | 0.24 | 0.55 | 0.58 |
| query_edit | chain | 100 | applyJoin | 8.8k | 11k | 0.08 | 0.08 | 0.31 | 0.32 |
| query_edit | chain | 100 | revision | 8.8k | 186 | 0.02 | 0.02 | 0.11 | 0.11 |
| graph_project | chain | 1000 | full | 89k | 189k | 1.45 | 1.49 | 4.21 | 4.22 |
| query_edit | chain | 1000 | applyJoin | 89k | 109k | 0.62 | 0.64 | 2.73 | 3.03 |
| graph_project | chain | 10000 | full | 917k | 1.97M | 24.7 | 26.0 | 74.2 | 77.7 |
| query_edit | chain | 10000 | applyJoin | 917k | 1.12M | 9.1 | 10.1 | 47.4 | 48.2 |
| query_edit | fanin-synced | 10000 | applyJoin | 3.27M | 3.70M | 26.3 | 26.9 | 123 | 126 |
| query_edit | fanin-synced | 10000 | revision | 3.27M | 223 | 16.8 | 19.0 | 60.0 | 60.8 |

---

## Findings

1. **RPC count:** 1 Host command per domain op (`graph_project` / `query_edit`) — meets “one cohesive user domain command = one RPC”.
2. **Serde dominates at 10k:** for chain `graph_project` full, compute ≈25 ms vs wire ≈74 ms (≈3×). Payloads approach 1–2 MiB response.
3. **`query_edit` ships full Project:** response size tracks document size (Mapping rows included). At 10k fan-in synced Sources, applyJoin wire p50 ≈123 ms / ≈3.3 MiB request.
4. **Unsynced fan-in pathological:** `query_edit` applyJoin on fan-in **without** pre-synced Sources catalog: n=10000 compute p50 ≈**3431 ms**, wire ≈**4161 ms**. Synced shape is ~100× faster on compute (26 ms). Real saved projects sync Sources; keep this as a warning for synthetic/incomplete docs.
5. **Revision op is cheap on the wire** when response is a token (~200 B); still pays request serialization of the full project.
6. **No graph session cache introduced** — measurements are cold typed calls per run.

---

## Recommendations (not implemented here)

- Compact `query_edit` request/response (patch / omit Mapping row bodies when unused).
- Optional Host-side Sources sync skip when already present (already reflected in `fanin-synced` shape).
- Consider revision-keyed graph evidence cache in Application only (already present for `graph_project`); do not add Rust project sessions without a measured need beyond these numbers.

---

## Reproduction

```bash
export PATH="$HOME/.rustup/toolchains/1.98.0-x86_64-unknown-linux-gnu/bin:$PATH"
cd backend
DWH_PERF_SIZES=100,1000,10000 DWH_PERF_RUNS=5 DWH_PERF_OUT=/tmp/perf-sot.json \
  cargo test -p dwh-host --release --test perf_sot -- --ignored --nocapture --test-threads=1
```
