//! Local framed JSON-RPC host for Electron / CLI (Unix socket / TCP loopback).
//!
//! Prints one of:
//!   `DWH_HOST_READY unix <path>`
//!   `DWH_HOST_READY tcp <port>`
//! on stdout when listening.
//!
//! Frame: u32 LE length + UTF-8 JSON (request cap 64 MiB)
//!   req:  {"id":1,"cmd":"preview_workspace","args":{...}}
//!   resp: {"id":1,"ok":true,"result":...} | {"id":1,"ok":false,"error":"..."}
//!
//! Transport is Tokio (plan `docs/technical/host-concurrency-model-tokio.md`); domain dispatch
//! (`HostState::dispatch`) stays synchronous and runs on the blocking pool.
//!
//! Per connection: one reader task, one writer task fed by a bounded mpsc, and
//! request routing by `command_catalog`:
//! - **reader-inline** (`cancel_running_query`, `join_prepare_progress`): executed on the
//!   reader itself — they never touch `db`, so Cancel is always read and answered.
//! - **heavy**: the single `HeavyScheduler` (lane supersede / Mutation FIFO, one DuckDB job).
//! - **concurrent** (async-detach or `db`-free commands): own task + `spawn_blocking`.
//! - **serial lane** (remaining catalog "Inline" commands that take `db`): one ordered
//!   lane per connection on the blocking pool, so the reader is never blocked behind `db`.
//!
//! Replies may be out of order; correlation is by `id`.

use dwh_host::command_catalog;
use dwh_host::heavy_scheduler::{HeavyBackend, HeavyScheduler};
use dwh_host::{configure_paths, HostError, HostState, RpcError};
use serde::Deserialize;
use serde_json::{json, Value};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, Semaphore};

#[cfg(unix)]
use tokio::net::UnixListener;

/// Largest accepted request frame (protocol constant, unchanged).
const MAX_FRAME_BYTES: usize = 64 * 1024 * 1024;
/// Concurrent connections served (`DWH_HOST_MAX_CONNECTIONS` overrides). Cancel stays
/// process-global; extra clients wait in the listen backlog.
const DEFAULT_MAX_CONNECTIONS: usize = 8;
/// Bounded outbound reply queue per connection (backpressure on request tasks).
const REPLY_CHANNEL_CAP: usize = 128;
/// Requests in flight per connection (excluding reader-inline). Exhaustion is answered
/// with a typed error instead of blocking the reader, so Cancel stays readable.
const MAX_IN_FLIGHT_PER_CONN: usize = 256;
/// Queued ordered-lane requests per connection.
const SERIAL_LANE_CAP: usize = 64;
/// Concurrent `db`-contending detached commands (`key_map_fuzzy_suggest`).
const DB_DETACH_PERMITS: usize = 4;
/// Concurrent external-network commands (`llm_chat`).
const EXTERNAL_IO_PERMITS: usize = 4;
/// ≥ heavy 1 + serial lanes + detach permits + polled/pure commands.
const MAX_BLOCKING_THREADS: usize = 128;
const WRITER_DRAIN_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Deserialize)]
struct RpcRequest {
    #[serde(default)]
    id: Option<u64>,
    cmd: String,
    #[serde(default)]
    args: Value,
}

/// Process-wide transport state shared by every connection.
struct Shared {
    state: Arc<HostState>,
    heavy: HeavyScheduler,
    db_detach: Semaphore,
    external_io: Semaphore,
}

fn main() {
    configure_paths();
    let state = match HostState::new() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("[dwh-host] failed to start DuckDB session: {e}");
            std::process::exit(1);
        }
    };

    let workers = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(2)
        .clamp(2, 4);
    let rt = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(workers)
        .max_blocking_threads(MAX_BLOCKING_THREADS)
        .thread_name("dwh-host")
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            eprintln!("[dwh-host] failed to start Tokio runtime: {e}");
            std::process::exit(1);
        }
    };

    let code = rt.block_on(run(state));
    // Do not wait for a (possibly still interrupted) blocking DuckDB job.
    rt.shutdown_background();
    std::process::exit(code);
}

async fn run(state: Arc<HostState>) -> i32 {
    let shared = Arc::new(Shared {
        heavy: HeavyScheduler::start(Arc::clone(&state) as Arc<dyn HeavyBackend>),
        state,
        db_detach: Semaphore::new(DB_DETACH_PERMITS),
        external_io: Semaphore::new(EXTERNAL_IO_PERMITS),
    });
    let max_conns = std::env::var("DWH_HOST_MAX_CONNECTIONS")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|n| *n > 0)
        .unwrap_or(DEFAULT_MAX_CONNECTIONS);
    let conns = Arc::new(Semaphore::new(max_conns));

    match bind_listener() {
        Ok(Listener::Unix { listener, path }) => {
            announce(&format!("unix {}", path.display()));
            eprintln!("[dwh-host] listening on unix {}", path.display());
            #[cfg(unix)]
            serve_unix(listener, path, shared, conns).await;
            #[cfg(not(unix))]
            {
                let _ = (listener, path, shared, conns);
                unreachable!();
            }
            0
        }
        Ok(Listener::Tcp { listener, port }) => {
            announce(&format!("tcp {port}"));
            eprintln!("[dwh-host] listening on tcp://127.0.0.1:{port}");
            serve_tcp(listener, shared, conns).await;
            0
        }
        Err(e) => {
            eprintln!("[dwh-host] bind failed: {e}");
            1
        }
    }
}

/// Readiness line: after bind, before the first accept. Stdout carries nothing else.
fn announce(what: &str) {
    println!("DWH_HOST_READY {what}");
    let _ = std::io::Write::flush(&mut std::io::stdout());
}

enum Listener {
    #[cfg_attr(not(unix), allow(dead_code))]
    Unix {
        #[cfg(unix)]
        listener: UnixListener,
        #[cfg(not(unix))]
        listener: (),
        path: PathBuf,
    },
    Tcp {
        listener: TcpListener,
        port: u16,
    },
}

fn bind_listener() -> Result<Listener, String> {
    #[cfg(unix)]
    {
        if std::env::var_os("DWH_HOST_TCP").is_none() {
            let dir = std::env::var_os("XDG_RUNTIME_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(std::env::temp_dir);
            let path = dir.join(format!("dwh-host-{}.sock", std::process::id()));
            let _ = std::fs::remove_file(&path);
            match UnixListener::bind(&path) {
                Ok(listener) => {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
                    return Ok(Listener::Unix { listener, path });
                }
                Err(e) => {
                    eprintln!("[dwh-host] unix bind failed ({e}), falling back to tcp");
                }
            }
        }
    }

    // `TcpListener::bind` (tokio) is async; the std bind keeps this fn sync-simple.
    let std_listener = std::net::TcpListener::bind("127.0.0.1:0").map_err(|e| e.to_string())?;
    std_listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let port = std_listener.local_addr().map_err(|e| e.to_string())?.port();
    let listener = TcpListener::from_std(std_listener).map_err(|e| e.to_string())?;
    Ok(Listener::Tcp { listener, port })
}

/// SIGTERM / SIGINT (unix) or Ctrl-C: interrupt the running statement, then exit
/// the accept loop so `SockGuard` removes the socket file.
async fn shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        let term = signal(SignalKind::terminate());
        let int = signal(SignalKind::interrupt());
        match (term, int) {
            (Ok(mut term), Ok(mut int)) => {
                tokio::select! {
                    _ = term.recv() => {}
                    _ = int.recv() => {}
                }
            }
            _ => std::future::pending::<()>().await,
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

#[cfg(unix)]
async fn serve_unix(
    listener: UnixListener,
    path: PathBuf,
    shared: Arc<Shared>,
    conns: Arc<Semaphore>,
) {
    struct SockGuard(PathBuf);
    impl Drop for SockGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }
    let _guard = SockGuard(path);

    let shutdown = shutdown_signal();
    tokio::pin!(shutdown);
    loop {
        let permit = tokio::select! {
            p = Arc::clone(&conns).acquire_owned() => match p { Ok(p) => p, Err(_) => break },
            _ = &mut shutdown => break,
        };
        let accepted = tokio::select! {
            r = listener.accept() => r,
            _ = &mut shutdown => break,
        };
        match accepted {
            Ok((stream, _)) => {
                let sh = Arc::clone(&shared);
                tokio::spawn(async move {
                    let (r, w) = stream.into_split();
                    if let Err(e) = serve_connection(r, w, sh).await {
                        eprintln!("[dwh-host] client error: {e}");
                    }
                    drop(permit);
                });
            }
            Err(e) => {
                eprintln!("[dwh-host] accept error: {e}");
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
    }
    shared.state.interrupt_running_query();
}

async fn serve_tcp(listener: TcpListener, shared: Arc<Shared>, conns: Arc<Semaphore>) {
    let shutdown = shutdown_signal();
    tokio::pin!(shutdown);
    loop {
        let permit = tokio::select! {
            p = Arc::clone(&conns).acquire_owned() => match p { Ok(p) => p, Err(_) => break },
            _ = &mut shutdown => break,
        };
        let accepted = tokio::select! {
            r = listener.accept() => r,
            _ = &mut shutdown => break,
        };
        match accepted {
            Ok((stream, _)) => {
                let _ = stream.set_nodelay(true);
                let sh = Arc::clone(&shared);
                tokio::spawn(async move {
                    let (r, w) = tcp_split(stream);
                    if let Err(e) = serve_connection(r, w, sh).await {
                        eprintln!("[dwh-host] client error: {e}");
                    }
                    drop(permit);
                });
            }
            Err(e) => {
                eprintln!("[dwh-host] accept error: {e}");
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
    }
    shared.state.interrupt_running_query();
}

fn tcp_split(
    stream: TcpStream,
) -> (
    tokio::net::tcp::OwnedReadHalf,
    tokio::net::tcp::OwnedWriteHalf,
) {
    stream.into_split()
}

struct LaneJob {
    id: Option<u64>,
    cmd: String,
    args: Value,
}

/// One connection: reader loop here, writer task + ordered lane as siblings.
async fn serve_connection<R, W>(mut reader: R, writer: W, shared: Arc<Shared>) -> Result<(), String>
where
    R: AsyncRead + Unpin + Send + 'static,
    W: AsyncWrite + Unpin + Send + 'static,
{
    let (tx, rx) = mpsc::channel::<Vec<u8>>(REPLY_CHANNEL_CAP);
    let mut writer_task = tokio::spawn(write_loop(writer, rx));

    let (lane_tx, lane_rx) = mpsc::channel::<LaneJob>(SERIAL_LANE_CAP);
    let lane_task = tokio::spawn(serial_lane(lane_rx, Arc::clone(&shared), tx.clone()));

    let in_flight = Arc::new(Semaphore::new(MAX_IN_FLIGHT_PER_CONN));

    let outcome: Result<(), String> = loop {
        let frame = tokio::select! {
            f = read_frame(&mut reader) => f,
            // Writer died (peer gone / write error): tear the connection down.
            _ = tx.closed() => break Err("reply writer closed".to_string()),
        };
        let body = match frame {
            Ok(b) => b,
            Err(FrameError::Eof) => break Ok(()),
            Err(FrameError::Other(e)) => break Err(e),
        };
        let rpc = match serde_json::from_slice::<RpcRequest>(&body) {
            Ok(r) => r,
            Err(e) => {
                // No id: the client cannot correlate this; keep serving.
                let mut reply = rpc_error_reply(None, RpcError::validation(format!("invalid json: {e}")));
                // No id to correlate: keep the historical id-less frame.
                if let Some(o) = reply.as_object_mut() {
                    o.remove("id");
                }
                if tx.send(encode_frame(&reply)).await.is_err() {
                    break Err("reply writer closed".to_string());
                }
                continue;
            }
        };
        let RpcRequest { id, cmd, args } = rpc;

        // Reader-inline: never takes `db`, never waits, bypasses every limit.
        if command_catalog::is_reader_inline(&cmd) {
            let reply = reply_value(id, shared.state.dispatch(&cmd, args));
            if tx.send(encode_frame(&reply)).await.is_err() {
                break Err("reply writer closed".to_string());
            }
            continue;
        }

        // Ordered lane: catalog "Inline" commands that take `db` (e.g. save/load project).
        let concurrent = command_catalog::is_async_detach(&cmd) || command_catalog::is_db_free(&cmd);
        if !concurrent {
            if let Err(mpsc::error::TrySendError::Full(job) | mpsc::error::TrySendError::Closed(job)) =
                lane_tx.try_send(LaneJob { id, cmd, args })
            {
                let reply = busy_reply(job.id);
                if tx.send(encode_frame(&reply)).await.is_err() {
                    break Err("reply writer closed".to_string());
                }
            }
            continue;
        }

        let Ok(permit) = Arc::clone(&in_flight).try_acquire_owned() else {
            let reply = busy_reply(id);
            if tx.send(encode_frame(&reply)).await.is_err() {
                break Err("reply writer closed".to_string());
            }
            continue;
        };
        let out = tx.clone();
        if command_catalog::is_heavy_rpc(&cmd) {
            // Enqueue HERE, synchronously in frame order: lane supersession depends on
            // arrival order, which a spawned task would not preserve. Only the wait is async.
            let pending = shared.heavy.submit(cmd, args);
            tokio::spawn(async move {
                let frame = encode_frame(&reply_value(id, pending.await));
                // A closed connection simply drops the reply; the job already ran.
                let _ = out.send(frame).await;
                drop(permit);
            });
        } else {
            let sh = Arc::clone(&shared);
            tokio::spawn(async move {
                let frame = run_concurrent(sh, id, cmd, args).await;
                let _ = out.send(frame).await;
                drop(permit);
            });
        }
    };

    // Stop producing; let queued replies drain briefly, then release the connection slot.
    drop(lane_tx);
    drop(tx);
    let _ = tokio::time::timeout(WRITER_DRAIN_TIMEOUT, lane_task).await;
    if tokio::time::timeout(WRITER_DRAIN_TIMEOUT, &mut writer_task).await.is_err() {
        writer_task.abort();
    }
    outcome
}

/// Sole owner of the write half; frames are never interleaved.
async fn write_loop<W: AsyncWrite + Unpin>(mut writer: W, mut rx: mpsc::Receiver<Vec<u8>>) {
    while let Some(frame) = rx.recv().await {
        if let Err(e) = writer.write_all(&frame).await {
            eprintln!("[dwh-host] reply write failed: {e}");
            return;
        }
        if let Err(e) = writer.flush().await {
            eprintln!("[dwh-host] reply flush failed: {e}");
            return;
        }
    }
    let _ = writer.shutdown().await;
}

/// Ordered per-connection lane for `db`-taking sync commands (never blocks the reader).
async fn serial_lane(mut rx: mpsc::Receiver<LaneJob>, shared: Arc<Shared>, tx: mpsc::Sender<Vec<u8>>) {
    while let Some(job) = rx.recv().await {
        let frame = run_blocking(Arc::clone(&shared.state), job.id, job.cmd, job.args).await;
        if tx.send(frame).await.is_err() {
            break;
        }
    }
}

/// Non-heavy concurrent commands → blocking pool (bounded for `db`/network waits).
async fn run_concurrent(shared: Arc<Shared>, id: Option<u64>, cmd: String, args: Value) -> Vec<u8> {
    let _permit = if command_catalog::is_external_io(&cmd) {
        shared.external_io.acquire().await.ok()
    } else if !command_catalog::is_db_free(&cmd) {
        shared.db_detach.acquire().await.ok()
    } else {
        None
    };
    run_blocking(Arc::clone(&shared.state), id, cmd, args).await
}

/// `HostState::dispatch` (sync) on the blocking pool; panic → `HostError::internal`.
async fn run_blocking(state: Arc<HostState>, id: Option<u64>, cmd: String, args: Value) -> Vec<u8> {
    let joined = tokio::task::spawn_blocking(move || {
        let result = catch_unwind(AssertUnwindSafe(|| state.dispatch(&cmd, args)));
        let result = match result {
            Ok(r) => r,
            Err(_) => {
                state.on_panic(&cmd);
                Err(HostError::internal(format!("command '{cmd}' panicked"), format!("panic:{cmd}")).into())
            }
        };
        encode_frame(&reply_value(id, result))
    })
    .await;
    match joined {
        Ok(frame) => frame,
        Err(e) => encode_frame(&reply_value(
            id,
            Err(HostError::internal(format!("command task failed: {e}"), "blocking_join").into()),
        )),
    }
}

fn busy_reply(id: Option<u64>) -> Value {
    reply_value(
        id,
        Err(HostError::conflict("Host busy: too many requests in flight on this connection.").into()),
    )
}

fn reply_value(id: Option<u64>, result: Result<Value, RpcError>) -> Value {
    match result {
        Ok(result) => json!({ "id": id, "ok": true, "result": result }),
        Err(error) => rpc_error_reply(id, error),
    }
}

fn rpc_error_reply(id: Option<u64>, error: RpcError) -> Value {
    let message = error.message();
    json!({
        "id": id,
        "ok": false,
        "error": message,
        "error_detail": error.detail(),
    })
}

#[derive(Debug, PartialEq, Eq)]
enum FrameError {
    Eof,
    Other(String),
}

async fn read_frame<R: AsyncRead + Unpin>(r: &mut R) -> Result<Vec<u8>, FrameError> {
    let mut len_buf = [0u8; 4];
    match r.read_exact(&mut len_buf).await {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Err(FrameError::Eof),
        Err(e) => return Err(FrameError::Other(e.to_string())),
    }
    let len = u32::from_le_bytes(len_buf) as usize;
    if len > MAX_FRAME_BYTES {
        return Err(FrameError::Other(format!("frame too large: {len}")));
    }
    let mut body = vec![0u8; len];
    r.read_exact(&mut body)
        .await
        .map_err(|e| FrameError::Other(e.to_string()))?;
    Ok(body)
}

/// Serialize + length-prefix outside any lock (done on the producing task).
fn encode_frame(value: &Value) -> Vec<u8> {
    let body = match serde_json::to_vec(value) {
        Ok(b) if b.len() <= u32::MAX as usize => b,
        Ok(_) => return encode_frame(&rpc_error_reply(
            value.get("id").and_then(Value::as_u64),
            RpcError::internal("reply too large for frame", "reply_too_large"),
        )),
        Err(e) => return encode_frame(&rpc_error_reply(
            value.get("id").and_then(Value::as_u64),
            RpcError::internal(format!("serialize reply: {e}"), "serialize_reply"),
        )),
    };
    let mut out = Vec::with_capacity(4 + body.len());
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(&body);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn frame_round_trip_le_u32() {
        let frame = encode_frame(&json!({"id": 1, "ok": true}));
        assert_eq!(u32::from_le_bytes(frame[..4].try_into().unwrap()) as usize, frame.len() - 4);
        let mut cur = std::io::Cursor::new(frame);
        let body = read_frame(&mut cur).await.unwrap();
        let v: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(v["id"], 1);
        assert_eq!(read_frame(&mut cur).await, Err(FrameError::Eof));
    }

    #[tokio::test]
    async fn oversize_frame_is_rejected() {
        let len = (MAX_FRAME_BYTES as u32 + 1).to_le_bytes();
        let mut cur = std::io::Cursor::new(len.to_vec());
        match read_frame(&mut cur).await {
            Err(FrameError::Other(e)) => assert!(e.contains("frame too large")),
            other => panic!("{other:?}"),
        }
    }

    // ---- In-process transport harness: real HostState over `tokio::io::duplex`. ----

    use std::collections::HashMap;
    use tokio::io::{DuplexStream, ReadHalf, WriteHalf};

    struct Client {
        r: ReadHalf<DuplexStream>,
        w: WriteHalf<DuplexStream>,
        replies: HashMap<u64, Value>,
    }

    impl Client {
        async fn send_raw(&mut self, bytes: &[u8]) {
            self.w.write_all(bytes).await.unwrap();
            self.w.flush().await.unwrap();
        }
        async fn send(&mut self, id: u64, cmd: &str, args: Value) {
            let frame = encode_frame(&json!({ "id": id, "cmd": cmd, "args": args }));
            self.send_raw(&frame).await;
        }
        async fn next_frame(&mut self, within: Duration) -> Option<Value> {
            let body = tokio::time::timeout(within, read_frame(&mut self.r)).await.ok()?.ok()?;
            Some(serde_json::from_slice(&body).unwrap())
        }
        /// Wait until the replies for `ids` have arrived (any order).
        async fn expect(&mut self, ids: &[u64], within: Duration) -> Vec<Value> {
            let deadline = tokio::time::Instant::now() + within;
            while !ids.iter().all(|i| self.replies.contains_key(i)) {
                let left = deadline.saturating_duration_since(tokio::time::Instant::now());
                let v = self
                    .next_frame(left)
                    .await
                    .unwrap_or_else(|| panic!("timed out waiting for replies {ids:?}; have {:?}", self.replies.keys()));
                if let Some(id) = v["id"].as_u64() {
                    self.replies.insert(id, v);
                }
            }
            ids.iter().map(|i| self.replies[i].clone()).collect()
        }
        fn has(&self, id: u64) -> bool {
            self.replies.contains_key(&id)
        }
    }

    fn harness() -> (Arc<HostState>, Client) {
        let state = HostState::new().unwrap();
        let shared = Arc::new(Shared {
            heavy: HeavyScheduler::start(Arc::clone(&state) as Arc<dyn HeavyBackend>),
            state: Arc::clone(&state),
            db_detach: Semaphore::new(DB_DETACH_PERMITS),
            external_io: Semaphore::new(EXTERNAL_IO_PERMITS),
        });
        let (client, server) = tokio::io::duplex(1 << 20);
        let (sr, sw) = tokio::io::split(server);
        tokio::spawn(serve_connection(sr, sw, shared));
        let (r, w) = tokio::io::split(client);
        (state, Client { r, w, replies: HashMap::new() })
    }

    const SHORT: Duration = Duration::from_secs(10);

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn cancel_and_polled_commands_answer_while_db_is_held() {
        let (state, mut c) = harness();
        // Hold the DuckDB session lock: heavy + db-taking commands now wait on it.
        let guard = state.db.lock().unwrap();

        c.send(1, "preview_pipeline", json!({ "steps": [] })).await; // heavy, blocks on db
        c.send(2, "get_app_settings", json!({})).await; // ordered lane, takes db
        // None of the following may queue behind the above:
        c.send(3, "cancel_running_query", json!({})).await;
        c.send(4, "graph_project", json!({})).await; // arg error, but must answer
        c.send(5, "join_prepare_progress", json!({})).await;
        c.send(6, "query_edit", json!({})).await;
        c.send(7, "join_prepare_status", json!({})).await;
        c.send(8, "host_api_info", json!({})).await;
        let r = c.expect(&[3, 4, 5, 6, 7, 8], SHORT).await;
        let info = &r[5]["result"];
        assert_eq!(r[5]["ok"], true, "host_api_info answers while db held: {}", r[5]);
        assert_eq!(info["apiFingerprint"], dwh_host::api_fingerprint());
        assert_eq!(info["rpcProtocolVersion"], dwh_host::HOST_RPC_PROTOCOL_VERSION);
        assert_eq!(info["projectFormatVersion"], dwh_pipeline::PROJECT_FORMAT_VERSION);
        assert!(info["commands"].as_array().unwrap().iter().any(|c| c == "query_edit"));
        assert_eq!(r[0]["ok"], true);
        assert_eq!(r[0]["result"], true, "cancel_running_query replies true");
        assert_eq!(r[2]["ok"], true);
        assert!(!c.has(1), "heavy job must still be waiting on db");
        assert!(!c.has(2), "db-taking command must still be waiting on db");

        drop(guard);
        let r = c.expect(&[1, 2], Duration::from_secs(60)).await;
        assert_eq!(r[1]["ok"], true, "{}", r[1]);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn preview_supersede_and_replies_correlate_by_id() {
        let (state, mut c) = harness();
        let guard = state.db.lock().unwrap();
        c.send(10, "preview_pipeline", json!({ "steps": [] })).await; // worker takes it, waits on db
        tokio::time::sleep(Duration::from_millis(200)).await;
        c.send(11, "preview_pipeline", json!({ "steps": [] })).await; // pending
        c.send(12, "preview_pipeline", json!({ "steps": [] })).await; // displaces 11
        let r = c.expect(&[11], SHORT).await;
        assert_eq!(r[0]["ok"], false);
        assert_eq!(r[0]["error_detail"]["kind"], "cancelled");
        assert_eq!(r[0]["error"], "Preview superseded.");
        assert!(!c.has(10) && !c.has(12));
        drop(guard);
        c.expect(&[10, 12], Duration::from_secs(60)).await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn invalid_json_replies_without_id_and_connection_continues() {
        let (_state, mut c) = harness();
        let junk = b"{not json";
        let mut frame = (junk.len() as u32).to_le_bytes().to_vec();
        frame.extend_from_slice(junk);
        c.send_raw(&frame).await;
        let v = c.next_frame(SHORT).await.expect("invalid-json reply");
        assert_eq!(v["ok"], false);
        assert!(v.get("id").is_none(), "no id on invalid json: {v}");
        assert!(v["error"].as_str().unwrap().starts_with("invalid json:"));

        c.send(1, "cancel_running_query", json!({})).await;
        c.send(2, "definitely_not_a_command", json!({})).await;
        let r = c.expect(&[1, 2], SHORT).await;
        assert_eq!(r[0]["ok"], true);
        assert_eq!(r[1]["ok"], false);
        assert_eq!(r[1]["error"], "unknown command 'definitely_not_a_command'");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn oversize_frame_closes_the_connection() {
        let (_state, mut c) = harness();
        c.send_raw(&(MAX_FRAME_BYTES as u32 + 1).to_le_bytes()).await;
        // Server drops the connection: reads end (EOF / reset) rather than hang.
        let r = tokio::time::timeout(SHORT, read_frame(&mut c.r))
            .await
            .expect("connection must close, not hang");
        assert!(r.is_err());
    }

    #[test]
    fn error_reply_keeps_typed_detail() {
        let v = rpc_error_reply(Some(7), HostError::cancelled("Preview superseded.").into());
        assert_eq!(v["id"], 7);
        assert_eq!(v["ok"], false);
        assert_eq!(v["error_detail"]["kind"], "cancelled");
        // Bare strings are never kind-less (X-025): they carry a structured Internal detail.
        let plain = rpc_error_reply(None, "x".into());
        assert_eq!(plain["error_detail"]["kind"], "internal");
        assert_eq!(plain["error"], "x");
        assert!(plain["id"].is_null());
    }
}
