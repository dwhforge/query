//! The single heavy-work scheduler (ADR-0031 / ADR-0056; plan
//! `docs/technical/host-concurrency-model-tokio.md` §9.4).
//!
//! One Tokio task owns the lane queues and runs **at most one** job at a time on the
//! blocking pool (`spawn_blocking`) — the DuckDB session is a single connection.
//! There is no second queue, no worker thread and no per-request thread.
//!
//! Lane semantics (unchanged from the former `Condvar` worker):
//! - `Preview` / `Analysis`: one pending slot each; a newer enqueue displaces the
//!   still-pending job, whose waiter receives `HostError::cancelled("Preview superseded.")`.
//!   A job that already started is never interrupted by supersession.
//! - `Mutation`: unbounded-order-preserving FIFO, never superseded.
//! - Priority when the worker is free: Mutation > Analysis > Preview.
//!
//! A panic inside a job is caught (`catch_unwind`), reported as `HostError::internal`,
//! and the scheduler keeps serving. NOTE: this requires `panic = "unwind"`; the workspace
//! release profile must not use `panic = "abort"`.

use crate::command_catalog::{self, HeavyLane};
use crate::error::{HostError, RpcError};
use serde_json::Value;
use std::collections::VecDeque;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Mutex, MutexGuard};
use tokio::sync::{oneshot, Notify};

/// Default max **pending** mutation jobs (not including the one currently executing).
/// Override with `DWH_HOST_MUTATION_QUEUE_DEPTH` (positive integer).
pub const DEFAULT_MUTATION_QUEUE_DEPTH: usize = 64;

/// Resolve the mutation pending-queue admission limit (process-wide).
pub fn mutation_queue_depth() -> usize {
    static DEPTH: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *DEPTH.get_or_init(|| {
        std::env::var("DWH_HOST_MUTATION_QUEUE_DEPTH")
            .ok()
            .and_then(|s| s.parse::<usize>().ok())
            .filter(|n| *n > 0)
            .unwrap_or(DEFAULT_MUTATION_QUEUE_DEPTH)
    })
}

/// Work executed by the scheduler. `execute` runs on the blocking pool and may take
/// the DuckDB lock; everything else is cheap and must not block.
pub trait HeavyBackend: Send + Sync + 'static {
    /// Cache hit that bypasses the queue entirely (no supersession, no interrupt).
    fn cache_hit(&self, _cmd: &str, _args: &Value) -> Option<Value> {
        None
    }

    /// Called synchronously on enqueue, before the job is queued.
    fn on_enqueue(&self, _cmd: &str) {}

    /// Run one job to completion (blocking).
    fn execute(&self, cmd: &str, args: Value) -> Result<Value, RpcError>;

    /// Called after `execute` panicked (e.g. clear a poisoned lock).
    fn on_panic(&self, _cmd: &str) {}
}

type Reply = oneshot::Sender<Result<Value, RpcError>>;

struct HeavyJob {
    cmd: String,
    args: Value,
    reply: Reply,
}

struct HeavyPending {
    preview: Option<HeavyJob>,
    analysis: Option<HeavyJob>,
    /// Ordered warehouse / KeyMap jobs (read + write). No replace / no supersession.
    /// Bounded by [`mutation_queue_depth`]; admission refuses when full.
    mutations: VecDeque<HeavyJob>,
    /// Max pending mutations (excludes the job currently executing on the worker).
    mutation_limit: usize,
}

impl Default for HeavyPending {
    fn default() -> Self {
        Self {
            preview: None,
            analysis: None,
            mutations: VecDeque::new(),
            mutation_limit: mutation_queue_depth(),
        }
    }
}

impl HeavyPending {
    /// Prefer mutations (FIFO), then analysis, then preview.
    fn take_next(&mut self) -> Option<HeavyJob> {
        self.mutations
            .pop_front()
            .or_else(|| self.analysis.take())
            .or_else(|| self.preview.take())
    }
}

struct Inner {
    backend: Arc<dyn HeavyBackend>,
    pending: Mutex<HeavyPending>,
    notify: Notify,
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, HeavyPending> {
        // The queue holds plain data; recover from poisoning rather than wedge.
        self.pending.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Cloneable handle to the one scheduler task.
#[derive(Clone)]
pub struct HeavyScheduler {
    inner: Arc<Inner>,
}

enum Queued {
    /// Queue-bypassing cache hit.
    Hit(Value),
    Wait(oneshot::Receiver<Result<Value, RpcError>>),
}

fn superseded() -> RpcError {
    HostError::cancelled("Preview superseded.").into()
}

fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(s) = payload.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s.clone()
    } else {
        "non-string panic payload".to_string()
    }
}

impl HeavyScheduler {
    /// Spawn the scheduler task on the current Tokio runtime.
    pub fn start(backend: Arc<dyn HeavyBackend>) -> Self {
        Self::start_with_mutation_limit(backend, mutation_queue_depth())
    }

    /// Like [`start`], but with an explicit pending-mutation admission limit (tests / embeds).
    pub fn start_with_mutation_limit(backend: Arc<dyn HeavyBackend>, mutation_limit: usize) -> Self {
        let limit = mutation_limit.max(1);
        let inner = Arc::new(Inner {
            backend,
            pending: Mutex::new(HeavyPending {
                mutation_limit: limit,
                ..HeavyPending::default()
            }),
            notify: Notify::new(),
        });
        tokio::spawn(run(Arc::clone(&inner)));
        Self { inner }
    }

    /// Enqueue a heavy command and await its result.
    ///
    /// Enqueue (including supersession of the displaced waiter) happens synchronously
    /// before the first `.await`, so call order is lane order.
    pub fn submit(
        &self,
        cmd: String,
        args: Value,
    ) -> impl std::future::Future<Output = Result<Value, RpcError>> + Send + 'static {
        let queued = self.enqueue(cmd, args);
        async move {
            match queued {
                Queued::Hit(value) => Ok(value),
                Queued::Wait(rx) => rx.await.unwrap_or_else(|_| {
                    Err(HostError::internal("heavy scheduler stopped", "heavy_scheduler").into())
                }),
            }
        }
    }

    fn enqueue(&self, cmd: String, args: Value) -> Queued {
        let backend = &self.inner.backend;
        if let Some(hit) = backend.cache_hit(&cmd, &args) {
            return Queued::Hit(hit);
        }
        backend.on_enqueue(&cmd);
        let lane = command_catalog::heavy_lane(&cmd).unwrap_or(HeavyLane::Analysis);
        let (tx, rx) = oneshot::channel();
        let job = HeavyJob { cmd, args, reply: tx };
        {
            let mut q = self.inner.lock();
            match lane {
                HeavyLane::Preview => {
                    if let Some(old) = q.preview.replace(job) {
                        let _ = old.reply.send(Err(superseded()));
                    }
                }
                HeavyLane::Analysis => {
                    if let Some(old) = q.analysis.replace(job) {
                        let _ = old.reply.send(Err(superseded()));
                    }
                }
                HeavyLane::Mutation => {
                    // Pending-only admission: the executing job is not in this deque.
                    if q.mutations.len() >= q.mutation_limit {
                        let limit = q.mutation_limit;
                        let _ = job.reply.send(Err(HostError::conflict(format!(
                            "Mutation queue full ({limit} pending); retry after in-flight warehouse work completes."
                        ))
                        .into()));
                        return Queued::Wait(rx);
                    }
                    q.mutations.push_back(job);
                }
            }
        }
        // `notify_one` stores a permit when the worker is busy: no lost wake-up.
        self.inner.notify.notify_one();
        Queued::Wait(rx)
    }
}

async fn run(inner: Arc<Inner>) {
    loop {
        let job = inner.lock().take_next();
        let Some(job) = job else {
            inner.notify.notified().await;
            continue;
        };
        let HeavyJob { cmd, args, reply } = job;
        let backend = Arc::clone(&inner.backend);
        let cmd_for_job = cmd.clone();
        let handle = tokio::task::spawn_blocking(move || {
            catch_unwind(AssertUnwindSafe(|| backend.execute(&cmd_for_job, args)))
        });
        let result = match handle.await {
            Ok(Ok(result)) => result,
            Ok(Err(payload)) => {
                eprintln!("[dwh-host] heavy job '{cmd}' panicked: {}", panic_message(payload.as_ref()));
                inner.backend.on_panic(&cmd);
                Err(HostError::internal(
                    format!("heavy job '{cmd}' panicked: {}", panic_message(payload.as_ref())),
                    format!("heavy_panic:{cmd}"),
                )
                .into())
            }
            Err(join) => {
                eprintln!("[dwh-host] heavy job '{cmd}' join error: {join}");
                inner.backend.on_panic(&cmd);
                Err(HostError::internal(
                    format!("heavy job '{cmd}' aborted: {join}"),
                    format!("heavy_join:{cmd}"),
                )
                .into())
            }
        };
        // Receiver may be gone (client disconnected); the job still ran to completion.
        let _ = reply.send(result);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc;
    use std::time::Duration;

    /// Backend whose jobs block until released; records execution order.
    struct Fake {
        order: Mutex<Vec<String>>,
        running: AtomicUsize,
        max_running: AtomicUsize,
        gate: Mutex<mpsc::Receiver<()>>,
        started: Mutex<mpsc::Sender<String>>,
        panics: AtomicUsize,
        poison_cleared: AtomicUsize,
        enqueued: Mutex<Vec<String>>,
    }

    impl HeavyBackend for Fake {
        fn cache_hit(&self, cmd: &str, _args: &Value) -> Option<Value> {
            (cmd == "preview_pipeline_cached").then(|| json!("cached"))
        }
        fn on_enqueue(&self, cmd: &str) {
            self.enqueued.lock().unwrap().push(cmd.to_string());
        }
        fn execute(&self, cmd: &str, args: Value) -> Result<Value, RpcError> {
            let n = self.running.fetch_add(1, Ordering::SeqCst) + 1;
            self.max_running.fetch_max(n, Ordering::SeqCst);
            let tag = args.get("tag").and_then(|v| v.as_str()).unwrap_or(cmd).to_string();
            self.order.lock().unwrap().push(tag.clone());
            let _ = self.started.lock().unwrap().send(tag.clone());
            if args.get("panic").is_some() {
                self.running.fetch_sub(1, Ordering::SeqCst);
                self.panics.fetch_add(1, Ordering::SeqCst);
                panic!("boom {tag}");
            }
            if args.get("gate").is_some() {
                self.gate.lock().unwrap().recv_timeout(Duration::from_secs(10)).unwrap();
            }
            self.running.fetch_sub(1, Ordering::SeqCst);
            Ok(json!({ "ran": tag }))
        }
        fn on_panic(&self, _cmd: &str) {
            self.poison_cleared.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn fake() -> (Arc<Fake>, mpsc::Sender<()>, mpsc::Receiver<String>) {
        let (gate_tx, gate_rx) = mpsc::channel();
        let (started_tx, started_rx) = mpsc::channel();
        (
            Arc::new(Fake {
                order: Mutex::new(vec![]),
                running: AtomicUsize::new(0),
                max_running: AtomicUsize::new(0),
                gate: Mutex::new(gate_rx),
                started: Mutex::new(started_tx),
                panics: AtomicUsize::new(0),
                poison_cleared: AtomicUsize::new(0),
                enqueued: Mutex::new(vec![]),
            }),
            gate_tx,
            started_rx,
        )
    }

    async fn wait_started(rx: &mpsc::Receiver<String>) -> String {
        for _ in 0..500 {
            if let Ok(t) = rx.try_recv() {
                return t;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("job did not start");
    }

    fn kind(e: &RpcError) -> Option<&HostError> {
        Some(e.detail())
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn preview_and_analysis_supersede_pending_only() {
        let (fk, gate, started) = fake();
        let sched = HeavyScheduler::start(fk.clone());
        // Occupy the worker.
        let running = tokio::spawn(sched.submit("write_key_map".into(), json!({"tag":"m0","gate":1})));
        assert_eq!(wait_started(&started).await, "m0");

        let p1 = tokio::spawn(sched.submit("preview_workspace".into(), json!({"tag":"p1"})));
        let a1 = tokio::spawn(sched.submit("join_diagnostics".into(), json!({"tag":"a1"})));
        tokio::task::yield_now().await;
        let p2 = tokio::spawn(sched.submit("preview_workspace".into(), json!({"tag":"p2"})));
        // Different analysis command still displaces the pending analysis slot.
        let a2 = tokio::spawn(sched.submit("explain_join_rows".into(), json!({"tag":"a2"})));
        tokio::time::sleep(Duration::from_millis(50)).await;

        // Displaced waiters fail immediately while m0 is still running.
        let p1r = p1.await.unwrap().unwrap_err();
        assert_eq!(kind(&p1r), Some(&HostError::cancelled("Preview superseded.")));
        let a1r = a1.await.unwrap().unwrap_err();
        assert_eq!(kind(&a1r), Some(&HostError::cancelled("Preview superseded.")));

        gate.send(()).unwrap();
        running.await.unwrap().unwrap();
        a2.await.unwrap().unwrap();
        p2.await.unwrap().unwrap();
        // Analysis outranks Preview; m0 (running) was never interrupted.
        assert_eq!(*fk.order.lock().unwrap(), vec!["m0", "a2", "p2"]);
        assert_eq!(fk.max_running.load(Ordering::SeqCst), 1);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn mutations_are_fifo_and_outrank_other_lanes() {
        let (fk, gate, started) = fake();
        let sched = HeavyScheduler::start(fk.clone());
        let busy = tokio::spawn(sched.submit("join_diagnostics".into(), json!({"tag":"busy","gate":1})));
        assert_eq!(wait_started(&started).await, "busy");

        let p = tokio::spawn(sched.submit("preview_pipeline".into(), json!({"tag":"p"})));
        let a = tokio::spawn(sched.submit("explain_join_key".into(), json!({"tag":"a"})));
        let m1 = tokio::spawn(sched.submit("write_key_map".into(), json!({"tag":"m1"})));
        let m2 = tokio::spawn(sched.submit("matching_dataset_decide".into(), json!({"tag":"m2"})));
        let m3 = tokio::spawn(sched.submit("read_key_map".into(), json!({"tag":"m3"})));
        tokio::time::sleep(Duration::from_millis(50)).await;
        gate.send(()).unwrap();
        for h in [busy, p, a, m1, m2, m3] {
            h.await.unwrap().unwrap();
        }
        assert_eq!(*fk.order.lock().unwrap(), vec!["busy", "m1", "m2", "m3", "a", "p"]);
        assert_eq!(fk.max_running.load(Ordering::SeqCst), 1);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn panic_becomes_internal_error_and_scheduler_survives() {
        let (fk, _gate, started) = fake();
        let sched = HeavyScheduler::start(fk.clone());
        let err = sched
            .submit("join_diagnostics".into(), json!({"tag":"bad","panic":1}))
            .await
            .unwrap_err();
        match kind(&err) {
            Some(HostError::Internal { message, .. }) => assert!(message.contains("boom bad"), "{message}"),
            other => panic!("expected internal, got {other:?}"),
        }
        assert_eq!(fk.poison_cleared.load(Ordering::SeqCst), 1);
        let _ = wait_started(&started).await;
        let ok = sched.submit("write_key_map".into(), json!({"tag":"after"})).await.unwrap();
        assert_eq!(ok["ran"], "after");
        let ok2 = sched.submit("preview_workspace".into(), json!({"tag":"after2"})).await.unwrap();
        assert_eq!(ok2["ran"], "after2");
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn cache_hit_bypasses_queue_and_supersession() {
        let (fk, gate, started) = fake();
        let sched = HeavyScheduler::start(fk.clone());
        let busy = tokio::spawn(sched.submit("join_diagnostics".into(), json!({"tag":"busy","gate":1})));
        assert_eq!(wait_started(&started).await, "busy");
        let pending = tokio::spawn(sched.submit("preview_workspace".into(), json!({"tag":"pending"})));
        tokio::time::sleep(Duration::from_millis(20)).await;
        // Cache hit returns while the worker is busy and does not displace `pending`.
        let hit = sched.submit("preview_pipeline_cached".into(), json!({})).await.unwrap();
        assert_eq!(hit, json!("cached"));
        assert!(!fk.enqueued.lock().unwrap().iter().any(|c| c == "preview_pipeline_cached"));
        gate.send(()).unwrap();
        busy.await.unwrap().unwrap();
        pending.await.unwrap().unwrap();
        assert_eq!(*fk.order.lock().unwrap(), vec!["busy", "pending"]);
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn mutation_queue_refuses_when_pending_full_without_dropping_accepted() {
        let (fk, gate, started) = fake();
        let sched = HeavyScheduler::start_with_mutation_limit(fk.clone(), 2);
        let busy = tokio::spawn(sched.submit("write_key_map".into(), json!({"tag":"m0","gate":1})));
        assert_eq!(wait_started(&started).await, "m0");

        let m1 = tokio::spawn(sched.submit("write_key_map".into(), json!({"tag":"m1"})));
        let m2 = tokio::spawn(sched.submit("write_key_map".into(), json!({"tag":"m2"})));
        tokio::time::sleep(Duration::from_millis(30)).await;
        let refused = sched
            .submit("write_key_map".into(), json!({"tag":"m3"}))
            .await
            .unwrap_err();
        match kind(&refused) {
            Some(HostError::Conflict { message }) => {
                assert!(message.contains("Mutation queue full"), "{message}");
            }
            other => panic!("expected conflict refusal, got {other:?}"),
        }

        gate.send(()).unwrap();
        busy.await.unwrap().unwrap();
        m1.await.unwrap().unwrap();
        m2.await.unwrap().unwrap();
        // Accepted mutations ran in FIFO order; refused job never executed.
        assert_eq!(*fk.order.lock().unwrap(), vec!["m0", "m1", "m2"]);
    }
}
