//! Resource-scoped synchronization for shared filesystem mutations.
//!
//! Process-local: keyed `Mutex` map so unrelated paths proceed concurrently.
//! Cross-process: Unix advisory `flock` on a sibling `.dwh-resource.lock` file
//! (settings, project files, export dirs, connections, matching progress).
//!
//! A Tokio/`std` mutex alone never claims multi-process safety — see
//! `docs/technical/host-concurrency-model-tokio.md` §11.

use crate::error::RpcError;
use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

/// Logical resource class for documentation / key prefixing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ResourceKind {
    ProjectFile,
    ExportDir,
    Settings,
    Connections,
    Secrets,
    MatchingProgress,
    Session,
}

impl ResourceKind {
    fn prefix(self) -> &'static str {
        match self {
            Self::ProjectFile => "project",
            Self::ExportDir => "export",
            Self::Settings => "settings",
            Self::Connections => "connections",
            Self::Secrets => "secrets",
            Self::MatchingProgress => "matching-progress",
            Self::Session => "session",
        }
    }
}

/// Canonical resource key: `{kind}:{normalized-absolute-path}`.
pub fn resource_key(kind: ResourceKind, path: &Path) -> String {
    let canon = canonicalize_for_key(path);
    format!("{}:{}", kind.prefix(), canon)
}

fn canonicalize_for_key(path: &Path) -> String {
    // Prefer filesystem canonicalize when the path (or parent) exists; otherwise
    // normalize lexical components so aliases like `./a` and `a` collide.
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("."))
            .join(path)
    };
    let resolved = abs
        .canonicalize()
        .or_else(|_| {
            abs.parent()
                .and_then(|p| p.canonicalize().ok())
                .map(|parent| parent.join(abs.file_name().unwrap_or_default()))
                .ok_or_else(|| std::io::Error::other("no parent"))
        })
        .unwrap_or(abs);
    let mut out = PathBuf::new();
    for c in resolved.components() {
        match c {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out.to_string_lossy().replace('\\', "/")
}

/// Process-wide keyed locks + optional cross-process flock.
#[derive(Default)]
pub struct ResourceGate {
    local: Mutex<HashMap<String, Arc<Mutex<()>>>>,
}

/// RAII guard: releases process-local mutexes and drops flock files on drop.
pub struct ResourceGuard {
    _local: Vec<MutexGuard<'static, ()>>,
    _arcs: Vec<Arc<Mutex<()>>>,
    _flocks: Vec<File>,
}

// Safety: guards hold Arc-backed mutexes; we transmute lifetimes to 'static while
// owning the Arcs in the same struct so the mutexes outlive the guards.
unsafe impl Send for ResourceGuard {}

impl ResourceGate {
    pub fn new() -> Self {
        Self::default()
    }

    fn local_mutex(&self, key: &str) -> Arc<Mutex<()>> {
        let mut map = self.local.lock().unwrap_or_else(|e| e.into_inner());
        map.entry(key.to_string())
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone()
    }

    /// Acquire one or more resource keys in **sorted** order (deadlock-free).
    ///
    /// When `cross_process` is true, also take an exclusive flock beside each path
    /// (Unix). On non-Unix, process-local serialization still applies.
    pub fn lock_keys(
        &self,
        keys: &[String],
        paths_for_flock: &[PathBuf],
        cross_process: bool,
    ) -> Result<ResourceGuard, RpcError> {
        let mut sorted = keys.to_vec();
        sorted.sort();
        sorted.dedup();

        let mut arcs = Vec::with_capacity(sorted.len());
        let mut local_guards: Vec<MutexGuard<'static, ()>> = Vec::with_capacity(sorted.len());
        for key in &sorted {
            let arc = self.local_mutex(key);
            let guard = arc.lock().map_err(|_| {
                RpcError::internal("resource lock poisoned", "resource_gate")
            })?;
            // Extend lifetime: Arc in `arcs` keeps mutex alive for Guard's life.
            let static_guard: MutexGuard<'static, ()> = unsafe { std::mem::transmute(guard) };
            arcs.push(arc);
            local_guards.push(static_guard);
        }

        let mut flocks = Vec::new();
        if cross_process {
            let mut flock_paths = paths_for_flock.to_vec();
            flock_paths.sort();
            flock_paths.dedup();
            for p in flock_paths {
                match try_flock_exclusive(&p) {
                    Ok(f) => flocks.push(f),
                    Err(e) => {
                        return Err(RpcError::conflict(format!(
                            "resource busy ({}): {e}",
                            p.display()
                        )));
                    }
                }
            }
        }

        Ok(ResourceGuard {
            _local: local_guards,
            _arcs: arcs,
            _flocks: flocks,
        })
    }

    pub fn lock_path(
        &self,
        kind: ResourceKind,
        path: &Path,
        cross_process: bool,
    ) -> Result<ResourceGuard, RpcError> {
        let key = resource_key(kind, path);
        self.lock_keys(&[key], &[path.to_path_buf()], cross_process)
    }
}

fn lock_file_beside(path: &Path) -> PathBuf {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "resource".into());
    parent.join(format!(".{name}.dwh-resource.lock"))
}

fn try_flock_exclusive(path: &Path) -> Result<File, String> {
    let lock_path = if path.is_dir() {
        path.join(".dwh-resource.lock")
    } else {
        lock_file_beside(path)
    };
    if let Some(parent) = lock_path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&lock_path)
        .map_err(|e| format!("open lock {}: {e}", lock_path.display()))?;
    flock_exclusive(&file)?;
    Ok(file)
}

#[cfg(unix)]
fn flock_exclusive(file: &File) -> Result<(), String> {
    use std::os::unix::io::AsRawFd;
    // LOCK_EX | LOCK_NB — non-blocking so we can surface Conflict instead of hanging forever.
    // Retry briefly for short critical sections.
    const LOCK_EX: i32 = 2;
    const LOCK_NB: i32 = 4;
    let fd = file.as_raw_fd();
    for attempt in 0..50 {
        let rc = unsafe { libc_flock(fd, LOCK_EX | LOCK_NB) };
        if rc == 0 {
            return Ok(());
        }
        let err = std::io::Error::last_os_error();
        if err.kind() != std::io::ErrorKind::WouldBlock
            && err.raw_os_error() != Some(11)
            && err.raw_os_error() != Some(35)
        {
            return Err(format!("flock: {err}"));
        }
        if attempt + 1 == 50 {
            return Err("flock: timed out waiting for exclusive lock".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    Err("flock: timed out".into())
}

#[cfg(unix)]
unsafe fn libc_flock(fd: i32, op: i32) -> i32 {
    // Avoid a libc crate dependency: declare flock from libc directly.
    extern "C" {
        fn flock(fd: i32, op: i32) -> i32;
    }
    flock(fd, op)
}

#[cfg(not(unix))]
fn flock_exclusive(_file: &File) -> Result<(), String> {
    // Process-local mutexes still serialize within one Host; multi-process is
    // best-effort via atomic_write on Windows.
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Barrier;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn tmp(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "dwh_rg_{label}_{}_{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn independent_paths_do_not_share_keys() {
        let a = resource_key(ResourceKind::ProjectFile, Path::new("/tmp/a.json"));
        let b = resource_key(ResourceKind::ProjectFile, Path::new("/tmp/b.json"));
        assert_ne!(a, b);
        let e1 = resource_key(ResourceKind::ExportDir, Path::new("/tmp/out"));
        let e2 = resource_key(ResourceKind::ExportDir, Path::new("/tmp/out"));
        assert_eq!(e1, e2);
    }

    #[test]
    fn concurrent_same_path_serializes_writes() {
        let dir = tmp("same");
        let path = dir.join("proj.json");
        std::fs::write(&path, b"0").unwrap();
        let gate = Arc::new(ResourceGate::new());
        let barrier = Arc::new(Barrier::new(2));
        let mut handles = vec![];
        for i in 1..=2 {
            let gate = gate.clone();
            let path = path.clone();
            let barrier = barrier.clone();
            handles.push(std::thread::spawn(move || {
                barrier.wait();
                let _g = gate
                    .lock_path(ResourceKind::ProjectFile, &path, false)
                    .unwrap();
                let cur: u32 = std::fs::read_to_string(&path).unwrap().parse().unwrap();
                std::thread::sleep(std::time::Duration::from_millis(30));
                std::fs::write(&path, (cur + i).to_string()).unwrap();
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
        let final_v: u32 = std::fs::read_to_string(&path).unwrap().parse().unwrap();
        // Serialized: 0→1→3 or 0→2→3 — never lost update to just 1 or 2.
        assert_eq!(final_v, 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn independent_paths_proceed_concurrently() {
        let dir = tmp("indep");
        let a = dir.join("a.json");
        let b = dir.join("b.json");
        std::fs::write(&a, b"a").unwrap();
        std::fs::write(&b, b"b").unwrap();
        let gate = Arc::new(ResourceGate::new());
        let barrier = Arc::new(Barrier::new(2));
        let started = Arc::new(Mutex::new(0u32));
        let mut handles = vec![];
        for path in [a.clone(), b.clone()] {
            let gate = gate.clone();
            let barrier = barrier.clone();
            let started = started.clone();
            handles.push(std::thread::spawn(move || {
                let _g = gate
                    .lock_path(ResourceKind::ProjectFile, &path, false)
                    .unwrap();
                *started.lock().unwrap() += 1;
                barrier.wait();
                // Both held locks simultaneously if keys differ.
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
        assert_eq!(*started.lock().unwrap(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn cancelled_or_failed_mutation_releases_lock() {
        let dir = tmp("release");
        let path = dir.join("settings.json");
        std::fs::write(&path, b"{}").unwrap();
        let gate = ResourceGate::new();
        {
            let _g = gate
                .lock_path(ResourceKind::Settings, &path, false)
                .unwrap();
            // Simulate failure / cancel by dropping without write.
        }
        let _g2 = gate
            .lock_path(ResourceKind::Settings, &path, false)
            .expect("lock must be free after drop");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn multi_key_acquires_sorted_order() {
        let dir = tmp("multi");
        let a = dir.join("a");
        let b = dir.join("b");
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        let gate = ResourceGate::new();
        let k1 = resource_key(ResourceKind::ExportDir, &a);
        let k2 = resource_key(ResourceKind::ExportDir, &b);
        // Reverse call order must still lock sorted — no deadlock with a peer.
        let gate2 = Arc::new(ResourceGate::new());
        let g = gate2.clone();
        let ka = k1.clone();
        let kb = k2.clone();
        let t = std::thread::spawn(move || {
            g.lock_keys(&[kb.clone(), ka.clone()], &[], false).unwrap();
        });
        let _g = gate.lock_keys(&[k1, k2], &[], false).unwrap();
        t.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn cross_process_flock_conflicts() {
        let dir = tmp("flock");
        let path = dir.join("proj.json");
        std::fs::write(&path, b"x").unwrap();
        let gate = ResourceGate::new();
        let _hold = gate
            .lock_path(ResourceKind::ProjectFile, &path, true)
            .unwrap();
        // Second gate (simulating another process's local map) still hits flock.
        let other = ResourceGate::new();
        let err = match other.lock_path(ResourceKind::ProjectFile, &path, true) {
            Err(e) => e,
            Ok(_) => panic!("second flock must Conflict"),
        };
        assert!(
            matches!(err.detail(), crate::error::HostError::Conflict { .. }),
            "got {:?}",
            err.detail()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
