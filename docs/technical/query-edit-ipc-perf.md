# Query Editing IPC performance (measured)

**Harness:** `cargo test -p dwh-host --release --test perf_sot -- --ignored`  
**Env:** `DWH_PERF_SIZES`, `DWH_PERF_RUNS`  
**Host layer:** compute (typed domain) / dispatch (serde Value) / wire (JSON string round-trip inside Host)  
**Not included:** socket latency, Electron renderer `JSON.stringify`, Application CAS.

## Headline numbers (release, this machine)

| Shape | N | Op | Req B | Resp B | Compute p50 | Wire p50 |
|---|---:|---|---:|---:|---:|---:|
| chain | 100 | applyJoin | 8.8k | 11k | 0.06 ms | 0.25 ms |
| fanin-synced | 100 | applyJoin | 31k | 36k | 0.14 ms | 0.59 ms |
| chain | 1_000 | applyJoin | 89k | 109k | 0.60 ms | 2.7 ms |
| fanin-synced | 1_000 | applyJoin | 320k | 364k | 1.9 ms | 8.1 ms |
| chain | 10_000 | applyJoin | 917k | 1.1M | 13 ms | 58 ms |
| fanin-synced | 10_000 | applyJoin | 3.3M | 3.7M | 32 ms | 137 ms |

`revision` (scalar response) stays cheap even at 10k (wire ~23–53 ms) because the **response** is tiny; request still carries the full Project.

## Alternatives evaluated

1. **Full Project request/response (current)** — preserves Rust validation + complete dependency evidence in one shot.
2. Full Project request + patch response — would cut response size (~half on chain) but still pay request serde.
3. Operation-specific compact request — largest win for 10k synced graphs; needs ADR for evidence/CAS identity.
4. Revision-bound edit context / Host session — not justified until multi-edit sessions dominate; adds Host state.

## Decision

**Retain full-Project `query_edit` for now.**

Reason: at 100–1_000 queries (typical projects) wire cost is single-digit milliseconds and dominated by correctness needs. At 10k synced Sources the payload is multi-megabyte and serde dominates compute (~4×), but that is an extreme synthetic; introducing compact DTOs or sessions without an ADR would risk incomplete dependency evidence. Revisit when product telemetry shows real projects approaching ~1k+ Queries with frequent edits.

Artifacts: `/tmp/dwh-perf-sot.json` (100/1000), `/tmp/dwh-perf-10k.json` (10000).
