# Host Concurrency and Resource Ownership

Current `dwh-host` behavior only. Related product contract: [ADR-0031](../adr/0031-execution-lifecycle.md) / [`openspec/specs/execution-lifecycle/`](../../openspec/specs/execution-lifecycle/spec.md). Domain ownership: [ADR-0056](../adr/0056-rust-domain-authority.md). OpenSpec follow-up for multi-connection admission as a **product** contract: [`../plans/host-concurrency-openspec.md`](../plans/host-concurrency-openspec.md).

Sources: `backend/crates/dwh-host/src/{main,api,heavy_scheduler,resource_gate,command_catalog,command_registry,error}.rs`, `backend/crates/dwh-engine/src/session.rs`, `packages/node-adapter/src/hostProcess.ts`.

---

## 1. Tokio connection lifecycle

- Process entry builds one `HostState` (opens the single in-memory DuckDB session) and runs a Tokio multi-thread runtime (2–4 workers; `max_blocking_threads = 128`).
- Listener: Unix socket by default (`$XDG_RUNTIME_DIR` or temp + `dwh-host-<pid>.sock`, mode `0600`, stale unlink). TCP `127.0.0.1:0` when `DWH_HOST_TCP` is set, on non-Unix, or if Unix bind fails.
- Readiness on stdout only: `DWH_HOST_READY unix <path>` or `DWH_HOST_READY tcp <port>`. Logs go to stderr.
- Accept loop admits concurrent connections under a semaphore (default max 8; `DWH_HOST_MAX_CONNECTIONS`). Each connection gets its own reader/writer/serial-lane tasks sharing the process `HostState`.
- Parent hosts (Desktop/CLI) spawn `dwh-host` and connect after readiness. Process exit is parent-driven.

## 2. Request dispatch

Wire: `u32` LE length + UTF-8 JSON (max request 64 MiB).

```text
req:  {"id": <u64?>, "cmd": "...", "args": {...}}
ok:   {"id": ..., "ok": true,  "result": ...}
err:  {"id": ..., "ok": false, "error": "...", "error_detail": {HostError}?}
```

Authoritative classification lives in `command_registry` / `command_catalog`:

| Class | Behavior |
|-------|----------|
| **Reader-inline** | Runs on the reader task (`DbFree` only), e.g. `cancel_running_query`, `join_prepare_progress` |
| **Heavy** | Enqueued on `HeavyScheduler` (order preserved at submit); awaited via oneshot |
| **Concurrent** | Detached `spawn_blocking` with permit limits (external I/O / limited db-detach) |
| **Serial lane** | Remaining inline DuckDB / filesystem commands: ordered per connection on the blocking pool |

Per-connection in-flight (non–reader-inline) is capped (256); overload returns `HostError::Conflict` (“Host busy…”). Replies may complete out of order; clients correlate by `id`.

## 3. Reader / writer tasks

- Stream is split: reader classifies and schedules work; a dedicated writer task owns the write half (bounded `mpsc`, capacity 128) and is the only flusher.
- Invalid JSON yields an error reply **without** `id`; the connection continues.
- Encode happens off the write lock; write failures on async paths are logged without necessarily tearing down the peer.

## 4. HeavyScheduler

- Single Tokio actor; **at most one** heavy job executes via `spawn_blocking` + `catch_unwind` (release profile requires `panic = "unwind"`).
- Lanes:
  - **Preview** — `preview_workspace`, `preview_pipeline`, `describe_workspace`: one pending slot; newer enqueue supersedes pending peer → `HostError::cancelled("Preview superseded.")`.
  - **Analysis** — other heavy commands: same pending supersession within the lane.
  - **Mutation** — KeyMap R/W, matching decide/drop/confirm/publish, progress save/restore: **FIFO**, never superseded. Pending admission depth default 64 (`DWH_HOST_MUTATION_QUEUE_DEPTH`); full → Conflict.
- When free, priority is **Mutation > Analysis > Preview**.
- Supersession affects **pending** work only; a running job is not preempted by enqueue alone.
- Cache hits may bypass the queue (no supersession).

## 5. Preview and Analysis supersession

- Newest pending Preview/Analysis wins; superseded waiters receive cancelled structured errors.
- Continuous Analysis traffic can starve Preview (no aging). Mutation always outranks both.
- Analysis supersession is **lane-wide**: any analysis command displaces any other pending analysis command.

## 6. Mutation ordering

- Warehouse mutations that are heavy serialize through the Mutation FIFO + single DuckDB worker.
- Non-heavy DuckDB/filesystem commands serialize per connection on the serial lane and still contend on `HostState.db`.
- After successful mutating KeyMap / matching-publish paths, Host invalidates preview LRU and join-prepare caches.

## 7. Cancellation and progress

- `cancel_running_query` is reader-inline: DuckDB interrupt via `QueryCancelHandle` (handle lives outside the connection mutex) and resets join-prepare progress.
- Cancel does **not** dequeue pending heavy waiters, clear the preview cache, or abort HTTP/subprocess/file I/O.
- Cancel is **process-global** today (shared interrupt handle across connections).
- Interrupt errors map to cancelled preview semantics (`"Preview cancelled."` / structured `Cancelled`).
- `join_prepare_progress` / status paths are intentionally light; status may report “not ready” under `db` contention instead of failing hard.
- Clients must ignore stale replies whose `id` is no longer the latest request for that UI surface.

## 8. DuckDB session ownership

- Exactly one in-memory `DbSession` per Host process (`HostState.db: Mutex<DbSession>`).
- Renderer/CLI never open DuckDB directly.
- Preview LRU capacity 8; keys from request fingerprints; sample vs full are distinct ([ADR-0041](../adr/0041-heavy-preview-sample.md)). Fast-path vs worker fingerprinting can diverge when workspace lowering is non-identity → cache miss, then recompute.

## 9. ResourceGate

- Process-local keyed mutex map for shared resources (project file, export dir, settings, connections, secrets, matching progress, session).
- Multi-key acquires sort keys to avoid deadlock.

## 10. Cross-process file locking

- On Unix, exclusive non-blocking `flock` on sibling `.{name}.dwh-resource.lock` (or directory `.dwh-resource.lock`) with short retry (~1s); timeout → Conflict.
- On non-Unix, flock is a no-op; process-local mutex + atomic write remain best-effort only.

## 11. Failure handling

- Heavy panics become `HostError::internal` when unwind works.
- Serial/heavy admission failures use Conflict with stable busy/queue-full messages.
- Connection close does not interrupt an in-flight heavy job; the reply may be dropped while the job finishes.
- Invalid frames / JSON: soft error or connection teardown depending on read path; see §2–§3.

## 12. Verified limitations

1. Multi-connection accept exists, but cancel and DuckDB remain process-global — not a multi-tenant Host.
2. Pending heavy work is not cancelled by `cancel_running_query`.
3. Analysis can starve Preview; Mutation can delay both.
4. `key_map_fuzzy_suggest` runs as concurrent db-detach work **outside** heavy lanes (no Preview/Mutation FIFO relative to the warehouse worker).
5. Windows cross-process locking is best-effort without flock.
6. Desktop and CLI both speak the same framed protocol; Desktop loads a bundled `HostProcess` runtime module while CLI imports `@dwhforge/node-adapter` (residual packaging note in plans).

Tokio is a **host-only** dependency (`dwh-host`). `dwh-pipeline` and `dwh-engine` stay free of Tokio.
