# Host concurrency model (current) and Tokio migration constraints

> **Implementation status:** steps 4–5 of §9.8 are implemented in `dwh-host`: Tokio transport in
> `main.rs`, the single scheduler in `heavy_scheduler.rs`, routing via `command_catalog`
> (`is_reader_inline` / `is_db_free` / `is_external_io` / `is_heavy_rpc` / `heavy_lane`).
> `HostState::dispatch` stays synchronous (heavy commands execute directly there; lane scheduling is
> transport-only). Release profile uses `panic = "unwind"` so heavy-job panics become `HostError::internal`.
> §1–§7 below describe the **pre-migration** code. OpenSpec change / ADR for the lifecycle
> contract deltas (multi-connection, busy error) is still owed.

Status: **plan / reference note** (not an ADR). Documents the code as it exists today and
the constraints a Tokio migration must preserve. Line numbers are approximate and refer to the
tree at the time of writing.

Related: [ADR-0031](../adr/0031-execution-lifecycle.md) /
[`openspec/specs/execution-lifecycle/`](../../openspec/specs/execution-lifecycle/spec.md)
(one DuckDB session, heavy worker, lane supersede rules, cancel contract),
[ADR-0056](../adr/0056-rust-domain-authority.md) (Host owns authoritative concurrency).
A real migration needs an OpenSpec change (and an ADR if it changes the lifecycle contract);
this note is input to that, not a substitute.

Sources:

- `backend/crates/dwh-host/src/main.rs` — listeners, framing, per-connection loop
- `backend/crates/dwh-host/src/api.rs` — `HostState`, `HeavyLane`, `HeavyPending`,
  `heavy_worker_loop`, `enqueue_heavy`, `dispatch`, `dispatch_locked`, `PreviewCache`
- `backend/crates/dwh-engine/src/session.rs` — `DbSession`, `QueryCancelHandle`
- `backend/crates/dwh-engine/src/join_prepare.rs` — `JoinPrepareProgress`, `set_prepare_progress`
- `backend/crates/dwh-engine/src/session_limits.rs` — `map_engine_error` (interrupt → cancel text)
- `packages/node-adapter/src/hostProcess.ts` — the only Host client transport
- `packages/application/src/queries/queryPreviewController.ts` — client-side cancel/newest-wins

There is **no tokio dependency** in `dwh-host` today (`serde`, `serde_json`, `ts-rs`, `ureq`,
`dwh-engine`, `dwh-pipeline`). All concurrency is `std::thread` + `std::sync`.

---

## 1. Connection accept model

- `main()` builds `HostState` (opens the single in-memory DuckDB session and spawns the
  heavy worker thread), then `bind_listener()`:
  - Unix (default on unix): `$XDG_RUNTIME_DIR` or `temp_dir` + `dwh-host-<pid>.sock`; stale file
    removed first; permissions set to `0600`; on bind failure falls back to TCP.
  - TCP: `127.0.0.1:0` (ephemeral port) when `DWH_HOST_TCP` is set, on non-unix, or after unix
    bind failure. `TCP_NODELAY` is set per accepted stream (TCP only).
- Readiness is signalled on **stdout**, flushed: `DWH_HOST_READY unix <path>` or
  `DWH_HOST_READY tcp <port>`. `HostProcess` parses this with a regex before connecting.
  Stdout must carry nothing else. Logs go to stderr.
- `serve_unix` / `serve_tcp` iterate `listener.incoming()` **on the main thread and call
  `handle_clonable_stream` inline**. That function loops until the client disconnects or a
  transport error occurs. Consequences:
  - **Connections are served one at a time.** A second client would sit in the listen backlog
    until the first closes. There is no thread-per-connection.
  - Accept errors are logged and the loop continues. A client error is logged and the loop
    returns to `accept`.
  - The process never exits on its own; lifetime is controlled by the parent (`HostProcess`
    kills the child on close/terminate). `SockGuard` removes the socket file only on a normal
    drop of `serve_unix` (not on kill).
- In practice there is exactly one client per Host process: each `HostProcess` instance
  (Electron `hosts/desktop/electron/main.mjs`, CLI `hosts/cli/src/main.ts`) spawns its own
  `dwh-host` and opens **one** socket to it.
- `HostState` is shared as `Arc<HostState>`; there is one per process (one DuckDB connection).

## 2. Per-connection request loop and which commands are async

Wire format (both directions): `u32 LE length` + UTF-8 JSON. Max accepted request frame is
64 MiB (`read_frame` errors out → connection loop returns an error → connection closed).

```text
req:  {"id": <u64?>, "cmd": "...", "args": {...}}
resp: {"id": ..., "ok": true,  "result": ...}
      {"id": ..., "ok": false, "error": "...", "error_detail": {HostError}?}
```

`handle_clonable_stream`:

1. `try_clone` the stream: **reader** stays on the loop thread; **writer** is
   `Arc<Mutex<Stream>>` shared with spawned threads.
2. Loop: `read_frame` → `serde_json::from_slice::<RpcRequest>` (`id: Option<u64>`, `cmd`,
   `args` default `null`).
   - `eof` → `Ok(())` (clean disconnect). Other read error → `Err`.
   - Invalid JSON → reply `{"ok":false,"error":"invalid json: …"}` **without an `id`**
     (the client cannot correlate it; `HostProcess` drops replies with an unknown/missing id)
     and continue.
3. Classify:

```rust
let async_cmd = cmd == "llm_chat"
    || cmd == "key_map_fuzzy_suggest"
    || cmd == "join_prepare_status"
    || HostState::is_heavy_rpc(&cmd);
```

- **async\_cmd == true** → `thread::spawn` one **unbounded, unnamed OS thread per request**
  that calls `state.dispatch(cmd, args)`, builds the reply, locks the writer Mutex, writes the
  frame. Write failures are only logged (`eprintln!`); the connection is not torn down.
  The loop immediately continues reading, so `cancel_running_query` can be read while heavy work runs.
- **async\_cmd == false** → `dispatch` runs **inline on the connection loop thread**; the loop
  does not read the next frame until it returns. A write failure here propagates (`?`) and closes
  the connection.

Which commands are async:

| Group | Commands | Notes |
|-------|----------|-------|
| `llm_chat` | `llm_chat` | Blocking `ureq` HTTP (connect 15 s, read 90 s). Takes **no** `db` lock; dispatched in `dispatch`, not through the heavy queue. |
| `key_map_fuzzy_suggest` | `key_map_fuzzy_suggest` | Spawned thread, but **not** in `is_heavy_rpc`: it goes `dispatch → dispatch_locked` and **competes for the `db` mutex directly**, bypassing the heavy queue (no lane, no supersession, no ordering vs. the worker). |
| `join_prepare_status` | `join_prepare_status` | Spawned so it can never block the read loop; uses `db.try_lock()` (§5). Not heavy. |
| Heavy (`is_heavy_rpc`) | `preview_workspace`, `preview_pipeline`, `describe_workspace`, `join_diagnostics`, `join_key_near_miss`, `explain_join_key`, `explain_join_rows`, `blame_unmatched_key`, `join_key_fuzzy_suggest`, `prepare_join_inputs`, `preview_prepared_join_side`, `install_dbt_venv`, `read_key_map`, `write_key_map`, and the `matching_*` set: `verify_join_tuples`, `verify_join_candidates`, `lookup_join_candidates`, `acquire_join`, `dataset_{estimate,evaluate,page,candidates,drop,decide,confirm_clear,review_stats,approved_page,compare,publish_source,publication_history}`, `progress_{save,restore,list}` | Go through `enqueue_heavy` (§3). The spawned thread blocks in `rx.recv()` until the worker replies. |

Everything else runs **inline** on the loop thread, in one of three ways inside `dispatch`:

- **Lock-free fast paths** (no `db` lock): `graph_project`, `join_prepare_progress`,
  `cancel_running_query` (§4, §5), `matching_run_cache_evict`, `matching_register_run_candidates`,
  `matching_caps`, `matching_retrieve`, `matching_validate_llm_intake`, `matching_accept_draft`,
  `matching_plan_commit`, `matching_authorize_{join,basic}_save`, `matching_{auto,basic_auto}_eligible`
  (these take only the short-lived `matching_run_cache` mutex), `get_llm_config`, `set_llm_config`
  (settings file I/O).
- **`dispatch_locked`** — the default arm. It does `let db = self.db.lock()` **first, for every
  command that reaches it**, including commands that never touch DuckDB (e.g. `save_project`,
  `load_project`, `get_app_settings`, `parse_export`, `list_export_tree`, `reference_*`,
  `sync/push/remove_key_map_*_export`, `preview_dbt_model`, `export_dbt`, `list_postgres_objects`,
  `test_postgres_connection`, `scan/diagnose/commit_pg_import`, `clear_join_prepare`). Several arms
  `drop(db)` early (`dbt_install_script`, `install_dbt_venv`, `get/set_global_connections`,
  `load_demo_workspace`, `list_help_labs`, …). Unknown commands return `unknown command '…'`
  from this arm — *after* taking the lock.
- **Hazard that exists today:** an inline command that reaches `dispatch_locked` blocks the
  connection loop while a heavy job holds `db`; **no frames (including `cancel_running_query`) are read
  in the meantime**. The only mitigation is that the known polled calls (`join_prepare_progress`,
  `join_prepare_status`) were made non-blocking. Any migration must not make this
  worse, and should make it better explicitly (§9).

## 3. Heavy lanes: supersession vs FIFO

Single global worker thread `dwh-heavy` (`heavy_worker_loop`), single `Mutex<HeavyPending>` +
`Condvar`. **At most one heavy job executes at a time** across all lanes and all request types
(the one `DbSession`).

```rust
struct HeavyPending {
    preview:   Option<HeavyJob>,      // supersedable slot
    analysis:  Option<HeavyJob>,      // supersedable slot
    mutations: VecDeque<HeavyJob>,    // FIFO, unbounded, never replaced
}
// take_next(): mutations.pop_front() → analysis.take() → preview.take()
struct HeavyJob { cmd, args, reply: SyncSender<Result<Value, RpcError>> }  // capacity 1
```

Lane assignment (`heavy_lane`):

| Lane | Commands | On enqueue |
|------|----------|-----------|
| `Preview` | `preview_workspace`, `preview_pipeline`, `describe_workspace` | Replace the **pending** preview job; the replaced job's waiter gets `HostError::cancelled("Preview superseded.")` |
| `Mutation` | `read_key_map`, `write_key_map`, `matching_dataset_{decide,confirm_clear,drop,publish_source}`, `matching_progress_{save,restore}` | `push_back` to FIFO. Never replaced, never cancelled by supersession |
| `Analysis` | every other heavy command (**default arm**: join prepare/diagnostics/explain/blame/near-miss/fuzzy, `matching_*` reads, acquire/verify/lookup, `preview_prepared_join_side`, `install_dbt_venv`, `matching_progress_list`, …) | Replace the **pending** analysis job; replaced waiter gets `Cancelled("Preview superseded.")` (same message text as preview) |

Properties that must be understood precisely:

- **Supersession only drops a not-yet-started job.** A job already taken by the worker is not
  interrupted by a newer enqueue. The only automatic interrupt on enqueue is
  `prepare_join_inputs` (it calls `interrupt_running_query()` so prepare can take the connection
  sooner). Everything else needs an explicit `cancel_running_query` from the client.
- Analysis supersession is **per lane and per command type is not distinguished**: a new
  `join_diagnostics` replaces a pending `explain_join_rows`, `matching_dataset_page`,
  `install_dbt_venv`, etc. (all share the `analysis` slot).
- Scheduling priority is **Mutation > Analysis > Preview**, evaluated each time the worker is
  free. A queued mutation can overtake an earlier-arrived preview; a continuous stream of
  analysis requests can starve preview (no aging).
- Mutations are strictly FIFO among themselves, but are **not** ordered relative to non-heavy
  commands that take `db` directly (§2: `key_map_fuzzy_suggest`, inline `dispatch_locked` commands).
- Cache hits skip the queue entirely (§6), so a cache-hit preview does not supersede anything
  and is not delayed by a running job.
- After a successful job `invalidate_caches_after_mutation(cmd)` runs, but only acts for
  `write_key_map` and `matching_dataset_publish_source`: clear `PreviewCache`, call
  `run_clear_join_prepare(&db)` (takes `db`), reset `join_prep_progress`. (It runs on the worker,
  before the reply is sent, so the mutation's caller observes cleared caches.)
- `heavy_running_fp: Mutex<Option<u64>>` stores a fingerprint of the running `(cmd,args)`
  (comment: "for coalesce"). **It is written but never read anywhere** — there is no coalescing
  implemented. Do not treat it as a feature to port; drop it or implement it deliberately.
- `enqueue_heavy` is a **synchronous call that blocks its calling thread** on
  `rx.recv()` until the worker replies (or the sender is dropped →
  `"heavy worker disconnected"`). Hence one blocked OS thread per in-flight heavy request,
  plus one per superseded-but-not-yet-woken request (they wake immediately via `send(Err)`).
- `is_preemptible_preview(cmd)` is `pub` but **unused** in the crate.
- The worker has no `catch_unwind`. A panic inside a job kills the `dwh-heavy` thread; that job's
  waiter gets `"heavy worker disconnected"`, and subsequent `enqueue_heavy` calls enqueue and then
  wait forever (until the client timeout, which Electron disables — `timeoutMs: 0`). The
  worker loop does recover poisoned `heavy_pending` (`into_inner`), but not a dead thread.
  A migration should define panic behavior explicitly.

Client-side contract (`queryPreviewController.ts`): the UI keeps its own newest-wins generation,
treats a `cancelled` `HostError` as non-error (ADR-0031), and `cancel()` both invalidates local
completion and sends `cancel_running_query`. `run()` does **not** call cancel; it relies on
Host-side supersession of pending jobs.

## 4. `cancel_running_query` and the DuckDB interrupt

- `DbSession::new()` takes `conn.interrupt_handle()` (`Arc<duckdb::InterruptHandle>`) and keeps
  it **outside** the `Mutex<Connection>`. `HostState` holds a clone as
  `preview_cancel: QueryCancelHandle`, **outside** `HostState.db` (comment: so cancel does not
  wait on the connection lock).
- `cancel_running_query` (in `dispatch`, no `db` lock, runs inline on the loop thread) →
  `interrupt_running_query()`:
  1. `preview_cancel.interrupt()` — DuckDB aborts whatever statement is currently executing on
     the connection (from any thread).
  2. Reset `join_prep_progress` to `JoinPrepareProgress::default()` (so progress polling does
     not stay `active` while the worker unwinds). Poisoned lock → silently skipped.
  3. Returns `true` always.
- What it does **not** do:
  - It does not identify a job. It interrupts *whatever* statement is on the connection —
    including a mutation (`write_key_map`, `matching_dataset_*`) or `prepare_join_inputs`.
  - It does not remove pending jobs from `HeavyPending`, and does not fail their waiters. After
    interrupt, the next pending job starts normally.
  - It does not interrupt non-DuckDB work (`llm_chat` HTTP, `install_dbt_venv` subprocess, file I/O).
  - It does not reset the preview cache.
- Effect on the interrupted request: DuckDB returns an interrupt error; `map_engine_error`
  (called in `DbSession::with_conn`) rewrites messages containing `interrupt error`,
  `query interrupted`, `interrupted`, `query cancelled/canceled` to the exact string
  `"Preview cancelled."`. The match is deliberately narrow (see test
  `map_cancel_does_not_match_path`). Note that this path produces a **plain error string**;
  the typed `HostError::Cancelled` is produced only by lane supersession (`"Preview superseded."`).
  Verified in `error.rs`: `From<String>` yields `RpcError::Message`, whose `detail()` is `None`, so
  the reply for an interrupted query has **no `error_detail`** (`kind: cancelled` is absent on the
  wire); only supersession carries `error_detail.kind == "cancelled"`. How the client's
  `isHostCancelled` treats the plain-string case was not audited.
- Interrupt timing semantics (e.g. whether an `interrupt()` that lands when no statement is running
  is cleared at the next statement start) are DuckDB/duckdb-rs behavior and **were not verified
  here**. The migration must keep the existing engine test
  `interrupt_aborts_long_query_without_holding_host_lock` green and add one for
  "cancel while idle, then run a query".
- `enqueue_heavy("prepare_join_inputs")` additionally sets progress to
  `{active: true, fraction: 0.01, stage: "queued", message: "Queued — waiting for engine…"}`
  and calls `interrupt_running_query()` (which then resets progress again — the "queued"
  update is written **before** the interrupt, so the interrupt's reset immediately overwrites it;
  the order is preserved as-is today).
  The progress slot is rewritten by the job itself via `set_prepare_progress` once it runs.

## 5. Lock-free / non-blocking fast paths

These exist to keep the UI responsive and to keep the read loop alive; they are part of the
behavioral contract.

| Command | Mechanism | Why |
|---------|-----------|-----|
| `graph_project` | Pure `dwh_pipeline::graph_authoring::project_graph_with_roots`; no `db`, no cache. Runs **inline** on the loop thread. | Authoring projection; must not wait on DuckDB. CPU-bound on the loop thread today. |
| `join_prepare_progress` | Clone of `join_prep_progress: Mutex<JoinPrepareProgress>`; poisoned → `default()`. Inline. | "Must not take `db` — prepare holds it while TEMP builds." UI polls. |
| `join_prepare_status` | Spawned thread; `lower_focused(...)` first (pure), then `self.db.try_lock()`; on contention returns a `JoinPrepareStatus { prepared: false, stale: false, all other fields None }`. | "Must not *wait* on `db`" — a blocked status poll would stall the loop so Cancel is never read (in its original inline form). Contention is reported as "not ready", not as error. |
| `cancel_running_query` | `preview_cancel.interrupt()` + progress reset; no `db`. Inline. | §4. |
| `matching_run_cache_*`, `matching_authorize_*`, `matching_*_eligible`, `matching_register_run_candidates` | Only `matching_run_cache: Mutex<MatchingRunCache>` for the duration of the call. Inline. | Process-local Matching evidence; no DuckDB. |

Notes:

- `join_prep_progress` is a leaf lock: written from the worker (via `set_prepare_progress`) while
  `db` is held, read/cleared from other threads without `db`.
- **Lock ordering observed:** `db` → `matching_run_cache` (nested in `matching_acquire_join`
  arms); `db` → `join_prep_progress`; `heavy_pending` is never held together with `db`;
  `preview_cache` is never held while taking `db`. Lock order must be preserved, or the locks
  replaced with something that cannot deadlock.
- `DbSession` itself contains further mutexes (`conn`, `postgres_ready`, `httpfs_ready`,
  errors, `join_prep`). `HostState.db` (`Mutex<DbSession>`) is the *outer* serialization point; inner `conn` lock
  is taken by `with_conn`. The interrupt handle is deliberately outside both.

## 6. Preview cache

- `preview_cache: Mutex<PreviewCache>`; `PreviewCache::new(8)` — LRU of **8** entries
  (`HashMap<u64, Value>` + `Vec<u64>` recency order; `get` promotes, `insert` evicts oldest).
  Stores the already-serialized `serde_json::Value` result.
- Key = `fingerprint_json(...)` = `DefaultHasher` (SipHash, **unkeyed/stable within a build**,
  not a cryptographic hash) over `serde_json::to_vec` of the parts:
  - `preview_pipeline`: `"pipeline"`, `steps`, `connections`.
  - `preview_workspace`: `"workspace"`, lowered workspace, `connections`, lowered `sources`,
    limit (`"full"` for `full_preview`, else the row limit, default `PREVIEW_SAMPLE_LIMIT`;
    ADR-0041: sample and full must not share an entry).
  - `describe_workspace`: `"describe"`, lowered workspace, `connections`, lowered `sources`.
- Three touch points:
  1. **Fast path** in `enqueue_heavy` → `preview_cache_lookup` *before* the queue (no worker,
     no supersession, no interrupt). Caller thread only locks `preview_cache`.
  2. **Worker re-check** inside `dispatch_heavy_job` right before taking `db` (a job queued
     behind another may now hit).
  3. **Insert** after a successful run, after `drop(db)`.
- Observation: for `preview_workspace`/`describe_workspace` the fast path hashes the **raw**
  request `workspace`/`sources`, while the worker hashes the **lowered** (`lower_for_operation`,
  with references/bindings/engine) values. The fast path therefore hits only when lowering is
  identity for that request; otherwise it silently falls through to the worker (which can still
  hit). The fast-path key also excludes `references`, `connection_bindings`, `execution_engine`
  and project file/uid. This is existing behavior; a migration must keep both keys consistent
  (preferably compute one key through one function) and must not widen what the fast path accepts.
- Invalidation: whole-cache `clear()` after successful `write_key_map` or
  `matching_dataset_publish_source` (§3). There is no TTL, no per-key invalidation, and the
  cache is **not** cleared by `cancel_running_query`, by connection close, or by non-heavy
  writes. Cancelled/failed jobs insert nothing.
- Cache is not the same as `MatchingRunCache` (`matching_run_cache.rs`): that is Matching
  acquire/retrieve evidence keyed by project/session with host-minted `run_id`,
  `evidence_revision` and `install_generation`; late/cancelled acquires fail in `try_install`.
  Its protocol is independent of Tokio but its mutex is touched from both heavy and inline paths.

## 7. Response correlation and the writer Mutex

- Correlation is **purely by `id`**. The Host echoes the request's `id` (`Option<u64>`, so a
  missing id yields `"id": null`). Replies can be **out of order**: the sync path replies in order
  of arrival, async replies whenever their thread finishes. `HostProcess` keeps
  `waiting: Map<number, {resolve,reject}>`, assigns `++nextId` per call, and rejects/ignores
  unknown ids. Per-request timeout (default 120 s; Electron passes `0` = disabled) calls
  `terminate()` for the **whole** host, not just the request.
- There is no server-side request registry: the Host does not know which `id`s are in flight,
  and cannot cancel by `id`.
- Writer: `Arc<Mutex<Stream>>` (cloned stream). `write_frame` does `serde_json::to_vec` **while the
  lock is held**, then `write_all(len)`, `write_all(body)`, `flush()`. The Mutex is what guarantees
  frames are not interleaved between the loop thread and spawned threads. A lock-poisoned error on the
  async path is logged only.
- Error serialization: `rpc_error_reply` emits `{"id","ok":false,"error": message}` plus
  `"error_detail": <HostError>` when the `RpcError` carries one (ADR-0029 typed `HostError`,
  kinds `validation|conflict|unsupported|cancelled|internal`). Success: `{"id","ok":true,"result"}`.
- Sizes: Host rejects request frames > 64 MiB; Host **does not** bound its own reply size
  (client `HostProcess.onData` terminates the host on a > 64 MiB frame).
- Any socket write or read failure on the client side calls `terminate` (kills the child).

## 8. Constraints the Tokio migration MUST preserve

Wire / protocol

1. Framing: `u32 LE` length + UTF-8 JSON; request cap 64 MiB; envelope shapes exactly as in §2/§7
   (`id`, `ok`, `result`, `error`, `error_detail`). `ts-rs`/typed `HostError` (ADR-0029) unchanged.
2. Readiness line on stdout (`DWH_HOST_READY unix <path>` / `tcp <port>`) after the listener is bound
   and **before** the first accept; stdout otherwise silent; diagnostics on stderr.
3. Unix socket default with `0600`, stale-file removal, `SockGuard` cleanup, TCP fallback on bind
   failure, `DWH_HOST_TCP` override, loopback-only TCP with `nodelay`. Tests and scripts rely on
   `DWH_HOST_TCP=1` (`tests/join_tuple_lifecycle.rs`, `scripts/stress/smoke_rpc.py`).
4. Replies may be out of order; correlation only by `id`; invalid-JSON reply without id, then continue.

Concurrency / lifecycle (ADR-0031)

5. **Exactly one DuckDB connection; at most one heavy job executing at a time**, for all lanes.
6. **Lane semantics**: Preview and Analysis are single replace-pending slots whose displaced waiter
   gets `HostError::cancelled("Preview superseded.")`; Mutation is unbounded-order-preserving FIFO
   and never superseded. Priority order Mutation > Analysis > Preview. Supersession never interrupts
   a running job.
7. **Cancel must be readable and effective while heavy work runs**: `cancel_running_query` must not
   queue behind the heavy scheduler, must not take `db`, must interrupt the current statement via the
   engine `InterruptHandle` kept outside the connection mutex, and must reset prepare progress.
   `prepare_join_inputs` enqueue keeps its interrupt + "queued" progress behavior (including its
   current ordering quirk, unless deliberately changed and tested).
8. **Polled commands never wait on DuckDB**: `join_prepare_progress` (no `db`), `join_prepare_status`
   (`try_lock` → "not ready" payload, never an error), `graph_project` (no `db`).
9. A stuck/slow command must not stop other frames on the same connection from being **read**
   (today achieved by thread-per-async-cmd; must hold for *every* command that can block on `db`, which
   is *stronger* than today — see §9).
10. Cache hits bypass the queue; cache cleared after successful `write_key_map` /
    `matching_dataset_publish_source` **before** that reply is sent; cache keys include the
    sample/full distinction (ADR-0041); LRU capacity 8.
11. `llm_chat` must not block DuckDB/preview RPCs (and the reverse).
12. Matching evidence protocol (`begin_acquire` → run → `try_install` with `install_generation`) —
    late/cancelled installs must fail loudly; do not reorder the cache lock around the acquire.
13. Error text/kinds: interrupt → `"Preview cancelled."`; supersession → `Cancelled`
    `"Preview superseded."`; `unknown command '…'`; `"heavy worker disconnected"`-class failures
    remain failures (but should become typed `Internal`).
14. Client assumptions (node-adapter): single connection, one socket, request timeout kills the host,
    no reconnect. Do not add features that need client changes without the Application SDK change process.

Domain / architecture

15. No domain-rule changes (ADR-0056): this is transport/scheduling inside `dwh-host`. Command
    semantics stay in `dwh-engine`/`dwh-pipeline`. Do not restructure crates.
16. Pre-production: no legacy-compat shims are required (ADR-0057), but wire compatibility with the
    current `HostProcess` is.

## 9. Recommended Tokio architecture

Goal: **replace** the current threading with Tokio — not run it beside the existing worker.
There must be exactly one heavy scheduler afterwards.

### 9.1 Shape

```text
tokio::net::{UnixListener|TcpListener}
   └─ accept loop (one task)
        └─ per connection task  ── reader half ──► request tasks (bounded)
                                                      │
                                   ┌──────────────────┼────────────────────┐
                                   ▼                  ▼                    ▼
                            Inline/fast class   Heavy scheduler       Blocking-misc class
                            (no db)             (single actor)        (db-lock / I/O)
                                   │                  │                    │
                                   └──────────── spawn_blocking ───────────┘
                                                      │
                                reply bytes ──► per-connection mpsc ──► writer task (owns write half)
```

### 9.2 Listeners and connections

- `tokio::net::UnixListener` / `TcpListener`; keep `bind_listener` logic, `0600`, `SockGuard`,
  readiness line, `DWH_HOST_TCP`. Print readiness only after bind.
- **Task per connection** (`tokio::spawn`), with `into_split()` halves. A single `HostState`
  (`Arc`) shared as today.
- Open decision (record in the OpenSpec change): today connections are *serialized*, and
  `cancel_running_query` is global to the one DuckDB connection. Task-per-connection allows multiple
  concurrent clients that can all cancel each other's work. Recommended: accept concurrently but
  bound by a `Semaphore` (small `MAX_CONNECTIONS`, configurable; default may be 1–2 to keep the
  current effective behavior), and document that cancel stays process-global. Do not introduce
  per-client cancel scoping as part of this migration.
- Framing: `tokio_util::codec::LengthDelimitedCodec` (little-endian, 4-byte length, `max_frame_length`
  = 64 MiB) or a hand-written `read_exact` equivalent. Keep identical error behavior (oversize →
  close connection).

### 9.3 Writer: mpsc instead of `Arc<Mutex<Stream>>`

- One **writer task per connection** owns the write half and drains a **bounded**
  `tokio::sync::mpsc::Sender<Bytes>` (e.g. 64–256). Request tasks serialize the reply
  (`serde_json::to_vec`) **before** sending (serialization no longer under any lock), prepend the
  length, and `send(frame).await`.
- Frames are never interleaved because only the writer task writes.
- Write failure → writer task ends → connection cancelled via a `CancellationToken`/drop of the
  receiver; request tasks that fail `send` just drop their result. Make this symmetric for the sync and
  async path (today the sync path closes the connection, the async path only logs).
- Keep "invalid json → reply without id → continue".

### 9.4 One heavy scheduler (do not duplicate)

Replace `HeavyPending` + `Condvar` + `dwh-heavy` thread + per-request `thread::spawn` +
`sync_channel` with a single async component. Do **not** keep the `std` worker thread and add a Tokio
queue in front of it, and do not add a second semaphore-based queue for heavy work.

- Implement it as one **scheduler actor task** (or a `Mutex<HeavyPending>` + `tokio::sync::Notify`
  — pick one) owning the same data structure: `preview` slot, `analysis` slot, `mutations` deque, same
  `take_next` priority, same lane table (`heavy_lane`).
- Request task: `enqueue(lane, cmd, args)` → `oneshot::Sender<Result<Value, RpcError>>`;
  `await` the `oneshot::Receiver`. On replace-pending, the scheduler sends
  `Err(HostError::cancelled("Preview superseded."))` on the displaced oneshot — identical semantics.
  `heavy worker disconnected` becomes the `RecvError` mapping (typed `Internal`).
- The actor runs **one job at a time** (concurrency = 1, which is the DuckDB constraint) with
  `tokio::task::spawn_blocking(move || state.dispatch_heavy_job(cmd, args))`, awaiting the `JoinHandle`.
  - A `JoinError` (panic) must reply with an `Internal` error and **keep the scheduler alive**
    (fixes today's dead-worker hang, §3).
  - Keep `invalidate_caches_after_mutation` on the success path, *before* replying.
- Cache fast path (`preview_cache_lookup`) stays in the request task *before* enqueue, using a
  single key function shared with the worker re-check (§6).
- Move the mis-routed commands into the scheduler or an explicit class (see 9.5): in particular
  `key_map_fuzzy_suggest` should be classified deliberately instead of being "async but not heavy".
- Delete `heavy_running_fp` and `is_preemptible_preview` unless a coalescing feature is actually
  specified.
- Replace the three ad-hoc predicates (`async_cmd` in `main.rs`, `is_heavy_rpc`, `heavy_lane`) with
  **one command classification table** (`enum CmdClass { Inline, Heavy(Lane), Blocking }`, a single
  `fn classify(cmd) -> CmdClass`) used by both `main` and `dispatch`, so the cmd lists cannot drift.

### 9.5 DuckDB and blocking work

- All DuckDB work, `ureq` HTTP (`llm_chat`), subprocess work (`install_dbt_venv`), and
  filesystem/settings I/O run in `spawn_blocking`, never on runtime worker threads. `DbSession` and
  `Mutex<DbSession>` stay `std::sync` (they are used from blocking threads and their guards must
  not be held across `.await`).
- Commands that today run inline and take `db` via `dispatch_locked` must **not** block the reader
  or a runtime worker: dispatch them as their own request task via `spawn_blocking`. Because they
  still contend on `std::sync::Mutex` with the heavy job, that permits many blocked pool threads
  → bound them (9.6). Preferred follow-up (needs review, behavior change): stop taking `db` for
  commands that never use it (settings, project file I/O, export parse/list, reference ops,
  demo/help loaders, `unknown command`) so they do not wait behind a heavy job at all; and route
  genuinely DuckDB-using sync commands through the scheduler Mutation lane if their ordering
  relative to other mutations matters. Do not change this silently — it alters observable latency/ordering.
- `graph_project` (pure CPU) → `spawn_blocking` (or `block_in_place`), no `db`, no scheduler.
- `cancel_running_query`, `join_prepare_progress` → tiny, can run inline in the request task (no
  blocking); they must **never** await the scheduler or `db`.
- `join_prepare_status` → `spawn_blocking` with the same `try_lock` + not-ready payload.
- Cancel remains a **synchronous `InterruptHandle::interrupt()` call**; do not turn it into a scheduler
  job. Optionally also cancel pending/queued waiters only if the spec is changed to say so (today it
  does not).
- Cooperative cancellation tokens do not replace the DuckDB interrupt: DuckDB statements only stop via
  `InterruptHandle`.

### 9.6 Bounded concurrency

Today everything is unbounded (a thread per async request; unbounded mutation queue; no cap on
connections). The migration should introduce limits **without changing the happy-path
semantics**:

| Resource | Bound | On exhaustion |
|----------|-------|---------------|
| Heavy execution | 1 (fixed) | queue per lane rules |
| Preview/Analysis pending | 1 each (existing) | supersede (existing) |
| Mutation FIFO | configurable cap (new; must be generous) | reply typed error (new, needs spec) — do not silently drop |
| Blocking-misc `db`-contending requests | `Semaphore` (small, e.g. 4–8) | await permit (backpressure on that connection's reader), never drop |
| In-flight requests per connection | `Semaphore`/`JoinSet` bound | stop reading frames until a permit frees; **but cancel/polled fast paths must bypass this limit** so Cancel is always readable |
| Connections | `Semaphore` | see 9.2 |
| Outbound reply channel | bounded mpsc | backpressure on request tasks |
| `spawn_blocking` pool | set `max_blocking_threads` explicitly (≥ heavy 1 + misc bound + llm + status + graph) | — |

Important: a per-connection in-flight cap that also gates the cancel path would reintroduce the
"Cancel never read" failure (§2 hazard). Classify and acquire permits **after** the fast-path
classification.

### 9.7 Shutdown and connection close

- Parent kills the process today; no graceful drain. On connection close: stop the reader, drop
  the writer channel; in-flight request tasks should complete or be dropped without panicking on
  `send` errors. Decide explicitly whether a closed connection should interrupt its running heavy job
  (today it does **not**).
- A Tokio runtime shutdown must not wait for a blocked DuckDB statement indefinitely; call
  `interrupt()` before dropping the runtime on shutdown if a signal path is added.
- Keep `SockGuard` semantics (cleanup on normal exit).

### 9.8 Migration steps (suggested)

1. OpenSpec change under `openspec/changes/` (proposal → specs delta against `execution-lifecycle` →
   design → tasks); ADR only if the lifecycle contract changes (e.g. mutation-queue cap, multi-connection).
2. Introduce `classify(cmd)` and make current code use it (pure refactor, no behavior change; tests
   for table parity with `async_cmd`/`is_heavy_rpc`/`heavy_lane`).
3. Add characterization tests *before* swapping the runtime (over a real socket, like
   `join_tuple_lifecycle.rs`): preview supersession, analysis supersession, mutation FIFO and
   priority order, cancel while heavy runs, cancel then new query, `join_prepare_status`
   during prepare, out-of-order replies, invalid JSON, oversize frame, cache hit bypass.
4. Swap listener/connection/writer to Tokio while still calling the existing scheduler.
5. Swap the scheduler to the async actor and delete the `std` worker, `Condvar`, `sync_channel`,
   per-request `thread::spawn`, `heavy_running_fp`, `is_preemptible_preview` in the same change.
6. Only then consider the optional behavior changes in 9.5/9.6 (lock-free classification of non-DuckDB
   commands, caps), each with its own spec delta.

## 10. Known gaps / things not verified

- How `isHostCancelled` (client) classifies an interrupted query, whose reply has no `error_detail`
  (§4). Preserve the exact current reply shape unless the client is updated together.
- DuckDB behavior for an interrupt issued while no statement is running.
- The fast-path/worker preview-key mismatch (§6) is documented from reading; no test confirms
  when it misses.
- Client-side behavior is described from `hostProcess.ts` and `queryPreviewController.ts` only; other
  consumers (`JoinLens.tsx`, `MappingQualityOverview.tsx`) call `cancel_running_query` directly and were
  not audited.

---

## 11. Resource ownership (cross-connection) — current guarantees

Tokio transport now accepts **multiple connections** into one `HostState`. Per-connection FIFO does
**not** imply global ordering. Explicit resource ownership:

| Resource | Owner / serialization | Notes |
|---|---|---|
| DuckDB session (`HostState.db`) | Process-global mutex; HeavyScheduler lanes | Mutations FIFO; Preview/Analysis supersede peers only |
| Heavy job queue | Single `HeavyScheduler` per Host process | Bounded admission → structured Conflict |
| Matching run cache | Process-global, keyed by session/project | Eviction is authoritative in Rust |
| App settings / secrets / global connections | `HostState.resources` keyed lock + Unix `flock` | Canonical path key; independent paths concurrent |
| Project document file | `ResourceKind::ProjectFile` + `atomic_fs` | Cross-connection + cross-process flock; Application CAS for in-memory Project |
| Export directory / dbt parse-build | `ResourceKind::ExportDir` on `export_dbt` / `build_export` / seed push | Same dir serializes; other dirs proceed |
| Matching progress root | `ResourceKind::MatchingProgress` | Path under project uid |
| External I/O (`llm_chat`) | `DbAffinity::ExternalIo` permit | Bounded separately from DuckDB |

### Process-local vs multi-process

- **Process-local:** `ResourceGate` keyed `Mutex` map (`resource_gate.rs`) — Desktop+CLI sharing one Host.
- **Multi-process:** sibling `.dwh-resource.lock` + exclusive `flock` (Unix). A Tokio mutex alone never
  claims multi-process safety. Conflict replies use `HostError::Conflict` when flock times out.
- Locks acquire in **sorted key order**; RAII drop releases on cancel/failure (no stale holds).

Independent db-free commands may run concurrently across connections. Commands that mutate the same
resource must not race: Heavy mutations share the scheduler FIFO; path mutations take `ResourceGate`
then `atomic_fs` / producer writes. Application `accept*Result` / `commitMappingProjectEdit` still
owns in-memory Project CAS (retry only when compute is idempotent).

`command_catalog` / `register_cmd!` now carries explicit `DbAffinity` + `reader_inline` so transport
routing does not maintain a second name table.
