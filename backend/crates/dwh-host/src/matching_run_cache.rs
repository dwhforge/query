//! Process-local Matching run evidence cache (Phase 1b / ADR-0056).
//!
//! Holds acquisition + retrieve snapshots so verify/lookup/commit-plan need not
//! resend full bodies. Not an editor session: drafts/selection stay in TS.
//!
//! Cache membership is **not** proof of current warehouse row freshness —
//! commit-time paths still re-verify affected keys.

use crate::commands::matching::MatchingJoinSnapshot;
use crate::error::HostError;
use dwh_engine::JoinTupleReport;
use std::collections::HashMap;
use std::time::Instant;
use serde::Serialize;

/// Concurrent cached runs (Trial/Mass multi-tab). Evict LRU beyond this.
pub const MATCHING_RUN_CACHE_MAX_RUNS: usize = 16;
/// Aggregate serialized snapshot budget. Evict LRU when exceeded.
pub const MATCHING_RUN_CACHE_MAX_BYTES: usize = 64 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchingRunCacheError {
    RunMissing,
    RunStale,
    RunSuperseded,
    CancelledInstall,
    /// Serialized snapshot exceeds cache budget (not process RSS).
    Oversized,
}

impl MatchingRunCacheError {
    pub fn code(self) -> &'static str {
        match self {
            Self::RunMissing => "run_missing",
            Self::RunStale => "run_stale",
            Self::RunSuperseded => "run_superseded",
            Self::CancelledInstall => "run_install_cancelled",
            Self::Oversized => "run_oversized",
        }
    }

    pub fn into_host_error(self) -> HostError {
        HostError::validation(format!("{}: matching run cache", self.code()))
    }
}

/// A tab has at most one usable run. Basic and Advanced differ in their evidence,
/// not in their cache lifecycle, capacity policy, or identity checks.
type SessionKey = (String, String);

#[derive(Debug)]
enum Evidence {
    Basic(JoinTupleReport),
    Advanced(MatchingJoinSnapshot),
}

#[derive(Debug)]
struct CacheEntry {
    run_id: String,
    // Basic has no revision in its report; Advanced uses the snapshot's revision.
    basic_revision: u64,
    evidence: Evidence,
    approx_bytes: usize,
    last_used: Instant,
}

impl CacheEntry {
    fn revision(&self) -> u64 {
        match &self.evidence {
            Evidence::Basic(_) => self.basic_revision,
            Evidence::Advanced(s) => s.evidence_revision,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MintedAcquire {
    pub run_id: String,
    pub evidence_revision: u64,
    pub install_generation: u64,
}

#[derive(Debug)]
pub struct MatchingRunCache {
    entries: HashMap<SessionKey, CacheEntry>,
    // Only outstanding acquisitions, not a permanent ledger of closed tabs.
    pending: HashMap<SessionKey, u64>,
    sequence: u64,
    max_runs: usize,
    max_bytes: usize,
}

impl Default for MatchingRunCache {
    fn default() -> Self {
        Self::new(MATCHING_RUN_CACHE_MAX_RUNS, MATCHING_RUN_CACHE_MAX_BYTES)
    }
}

// Count serialized bytes without allocating a second complete JSON snapshot.
fn serialized_size<T: Serialize>(value: &T) -> Result<usize, MatchingRunCacheError> {
    #[derive(Default)]
    struct Counter(usize);
    impl std::io::Write for Counter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 = self.0.saturating_add(bytes.len());
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
    }
    let mut counter = Counter::default();
    serde_json::to_writer(&mut counter, value).map_err(|_| MatchingRunCacheError::Oversized)?;
    Ok(counter.0)
}

impl MatchingRunCache {
    pub fn new(max_runs: usize, max_bytes: usize) -> Self {
        Self {
            entries: HashMap::new(),
            pending: HashMap::new(),
            sequence: 0,
            max_runs: max_runs.max(1),
            max_bytes: max_bytes.max(1),
        }
    }

    pub fn project_key(project_uid: Option<&str>, project_file: Option<&str>) -> String {
        if let Some(uid) = project_uid.map(str::trim).filter(|s| !s.is_empty()) {
            return format!("uid:{uid}");
        }
        if let Some(file) = project_file.map(str::trim).filter(|s| !s.is_empty()) {
            return format!("file:{file}");
        }
        "anon".into()
    }

    fn key(project_key: &str, session_id: &str) -> SessionKey {
        (project_key.to_owned(), session_id.to_owned())
    }

    /// A process-wide generation cannot be reused after tab/project eviction.
    pub fn begin_acquire(&mut self, project_key: &str, session_id: &str) -> MintedAcquire {
        self.sequence = self.sequence.checked_add(1).expect("Matching run sequence exhausted");
        let seq = self.sequence;
        let key = Self::key(project_key, session_id);
        self.pending.insert(key, seq);
        // Failed/abandoned acquisition tickets cannot accumulate without bound.
        if self.pending.len() > self.max_runs {
            if let Some(oldest) = self.pending.iter().min_by_key(|(_, generation)| **generation).map(|(k, _)| k.clone()) {
                self.pending.remove(&oldest);
            }
        }
        MintedAcquire {
            run_id: format!("{session_id}:{seq}"),
            evidence_revision: seq,
            install_generation: seq,
        }
    }

    pub fn cancel_acquire(&mut self, project_key: &str, session_id: &str) {
        self.pending.remove(&Self::key(project_key, session_id));
    }

    pub fn evict_session(&mut self, project_key: &str, session_id: &str) {
        let key = Self::key(project_key, session_id);
        self.pending.remove(&key);
        self.entries.remove(&key);
    }

    pub fn evict_project(&mut self, project_key: &str) {
        self.entries.retain(|(project, _), _| project != project_key);
        self.pending.retain(|(project, _), _| project != project_key);
    }

    fn install(&mut self, key: SessionKey, generation: u64, entry: CacheEntry) -> Result<(), MatchingRunCacheError> {
        if self.pending.get(&key) != Some(&generation) {
            return Err(MatchingRunCacheError::CancelledInstall);
        }
        self.pending.remove(&key);
        if entry.approx_bytes > self.max_bytes {
            return Err(MatchingRunCacheError::Oversized);
        }
        // Replacing a run releases the old evidence immediately, including when
        // switching producers. There is no reason to retain unusable snapshots.
        self.entries.insert(key.clone(), entry);
        self.enforce_bounds(&key);
        Ok(())
    }

    pub fn try_install_basic(
        &mut self, project_key: &str, session_id: &str,
        minted: &MintedAcquire, report: JoinTupleReport,
    ) -> Result<(), MatchingRunCacheError> {
        let approx_bytes = serialized_size(&report)?;
        self.install(Self::key(project_key, session_id), minted.install_generation, CacheEntry {
            run_id: minted.run_id.clone(),
            basic_revision: minted.evidence_revision,
            evidence: Evidence::Basic(report), approx_bytes, last_used: Instant::now(),
        })
    }

    pub fn try_install(
        &mut self, project_key: &str, install_generation: u64, snapshot: MatchingJoinSnapshot,
    ) -> Result<(), MatchingRunCacheError> {
        let key = Self::key(project_key, &snapshot.session_id);
        let approx_bytes = serialized_size(&snapshot)?;
        self.install(key, install_generation, CacheEntry {
            run_id: snapshot.run_id.clone(), basic_revision: 0,
            evidence: Evidence::Advanced(snapshot), approx_bytes, last_used: Instant::now(),
        })
    }

    fn entry(&mut self, key: &SessionKey, run_id: &str, revision: u64) -> Result<&mut CacheEntry, MatchingRunCacheError> {
        let entry = self.entries.get_mut(key).ok_or(MatchingRunCacheError::RunMissing)?;
        if entry.run_id != run_id { return Err(MatchingRunCacheError::RunSuperseded); }
        if entry.revision() != revision { return Err(MatchingRunCacheError::RunStale); }
        entry.last_used = Instant::now();
        Ok(entry)
    }

    pub fn get_basic(&mut self, project_key: &str, session_id: &str, run_id: &str, evidence_revision: u64) -> Result<JoinTupleReport, MatchingRunCacheError> {
        match &self.entry(&Self::key(project_key, session_id), run_id, evidence_revision)?.evidence {
            Evidence::Basic(report) => Ok(report.clone()),
            Evidence::Advanced(_) => Err(MatchingRunCacheError::RunMissing),
        }
    }

    fn advanced(entry: &mut CacheEntry, semantic: Option<u64>) -> Result<&mut MatchingJoinSnapshot, MatchingRunCacheError> {
        match &mut entry.evidence {
            Evidence::Advanced(s) if semantic.map_or(true, |v| v == s.plan.semantic_revision) => Ok(s),
            Evidence::Advanced(_) => Err(MatchingRunCacheError::RunStale),
            Evidence::Basic(_) => Err(MatchingRunCacheError::RunMissing),
        }
    }

    pub fn with_snapshot_mut<R>(
        &mut self, project_key: &str, session_id: &str, run_id: &str,
        evidence_revision: u64, expected_semantic_revision: Option<u64>,
        f: impl FnOnce(&mut MatchingJoinSnapshot) -> R,
    ) -> Result<R, MatchingRunCacheError> {
        let key = Self::key(project_key, session_id);
        let max_bytes = self.max_bytes;
        let entry = self.entry(&key, run_id, evidence_revision)?;
        let snapshot = Self::advanced(entry, expected_semantic_revision)?;
        let out = f(snapshot);
        let size = serialized_size(snapshot);
        match size {
            Ok(n) if n <= max_bytes => entry.approx_bytes = n,
            _ => {
                self.entries.remove(&key);
                return Err(MatchingRunCacheError::Oversized);
            }
        }
        self.enforce_bounds(&key);
        Ok(out)
    }

    pub fn get(&mut self, project_key: &str, session_id: &str, run_id: &str, evidence_revision: u64,
        expected_semantic_revision: Option<u64>,
    ) -> Result<MatchingJoinSnapshot, MatchingRunCacheError> {
        let entry = self.entry(&Self::key(project_key, session_id), run_id, evidence_revision)?;
        Ok(Self::advanced(entry, expected_semantic_revision)?.clone())
    }

    pub fn len(&self) -> usize { self.entries.len() }

    // With at most 16 entries, deriving the total is cheaper than maintaining
    // a second mutable counter and risking drift on registry changes.
    pub fn total_bytes(&self) -> usize {
        self.entries.values().map(|e| e.approx_bytes).sum()
    }

    fn enforce_bounds(&mut self, keep: &SessionKey) {
        while self.len() > self.max_runs || self.total_bytes() > self.max_bytes {
            let victim = self.entries.iter().filter(|(key, _)| *key != keep)
                .min_by_key(|(_, entry)| entry.last_used).map(|(key, _)| key.clone());
            match victim {
                Some(key) => { self.entries.remove(&key); }
                None => break,
            }
        }
    }

    #[cfg(test)]
    fn age_entry(&mut self, project_key: &str, session_id: &str, _run_id: &str, ago_secs: u64) {
        if let Some(e) = self.entries.get_mut(&Self::key(project_key, session_id)) {
            e.last_used = Instant::now().checked_sub(std::time::Duration::from_secs(ago_secs)).unwrap_or_else(Instant::now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dwh_engine::{
        MatchingAmbiguityPolicy, MatchingFieldRole, MatchingJoinAcquisition, MatchingJoinScope,
        MatchingPlan, MatchingPlanComparison, MatchingRetrieveResult, MatchingRunMetrics,
        MatchingRunMode, MatchingScopeKind, MatchingSourceRow, MatchingTargetRow,
    };

    fn snap(session: &str, run: &str, evidence: u64, sem: u64) -> MatchingJoinSnapshot {
        MatchingJoinSnapshot {
            session_id: session.into(),
            run_id: run.into(),
            evidence_revision: evidence,
            plan: MatchingPlan {
                source_ref: "fact".into(),
                target_ref: "dim".into(),
                map_key_fields: vec!["k".into()],
                target_identity_fields: vec!["id".into()],
                comparisons: vec![MatchingPlanComparison {
                    source_field: "k".into(),
                    target_field: "k".into(),
                    role: MatchingFieldRole::SoftSignal,
                }],
                normalization: vec![],
                outputs: vec!["id".into()],
                ambiguity: MatchingAmbiguityPolicy::LeaveForManual,
                scope: MatchingScopeKind::Full,
                semantic_revision: sem,
                ui_revision: 0,
            },
            acquisition: MatchingJoinAcquisition {
                query_id: "fact".into(),
                join_index: 1,
                right_query_id: "dim".into(),
                scope: MatchingJoinScope::All,
                source_fields: vec!["k".into()],
                target_fields: vec!["id".into(), "k".into()],
                source_rows: vec![MatchingSourceRow {
                    map_key: vec!["a".into()],
                    fields: Default::default(),
                    affected_source_rows: 1,
                }],
                target_rows: vec![],
                source_key_cap: 1000,
                target_row_cap: 1000,
                target_occurrences: 0,
                complete: true,
            },
            retrieval: MatchingRetrieveResult {
                candidates: vec![],
                proposals: vec![],
                metrics: MatchingRunMetrics {
                    mode: MatchingRunMode::Trial,
                    keys_requested: 0,
                    keys_processed: 0,
                    keys_unprocessed: 0,
                    candidates_scored: 0,
                    llm_calls: 0,
                    llm_retries: 0,
                    duration_ms: 0,
                    stop_reason: Some("complete".into()),
                    key_cap: 20,
                    shortlist_per_key: 40,
                    llm_per_key: 10,
                    max_llm_calls: 220,
                    local_universe: 10000,
                },
                llm_candidate_ids_by_proposal: Default::default(),
                candidate_scores_by_proposal: Default::default(),
            },
        }
    }

    #[test]
    fn install_get_and_late_cancel() {
        let mut cache = MatchingRunCache::new(4, 1024 * 1024);
        let pk = MatchingRunCache::project_key(Some("p1"), None);
        let minted = cache.begin_acquire(&pk, "s1");
        assert_eq!(minted.run_id, "s1:1");
        assert_eq!(minted.evidence_revision, 1);
        let s = snap("s1", &minted.run_id, minted.evidence_revision, 2);
        cache.try_install(&pk, minted.install_generation, s.clone()).unwrap();
        let got = cache.get(&pk, "s1", "s1:1", 1, Some(2)).unwrap();
        assert_eq!(got.run_id, "s1:1");

        cache.cancel_acquire(&pk, "s1");
        let late = snap("s1", "s1:late", 2, 2);
        assert_eq!(
            cache.try_install(&pk, minted.install_generation, late).unwrap_err(),
            MatchingRunCacheError::CancelledInstall
        );
    }

    #[test]
    fn superseded_after_new_run() {
        let mut cache = MatchingRunCache::new(4, 1024 * 1024);
        let pk = MatchingRunCache::project_key(None, Some("/tmp/a.dwhq"));
        let g1 = cache.begin_acquire(&pk, "s1");
        cache.try_install(&pk, g1.install_generation, snap("s1", &g1.run_id, g1.evidence_revision, 1)).unwrap();
        let g2 = cache.begin_acquire(&pk, "s1");
        cache.try_install(&pk, g2.install_generation, snap("s1", &g2.run_id, g2.evidence_revision, 1)).unwrap();
        assert_eq!(
            cache.get(&pk, "s1", &g1.run_id, g1.evidence_revision, None).unwrap_err(),
            MatchingRunCacheError::RunSuperseded
        );
        assert!(cache.get(&pk, "s1", &g2.run_id, g2.evidence_revision, None).is_ok());
    }

    #[test]
    fn stale_evidence_and_missing() {
        let mut cache = MatchingRunCache::default();
        let pk = MatchingRunCache::project_key(Some("p"), None);
        let g = cache.begin_acquire(&pk, "s");
        cache.try_install(&pk, g.install_generation, snap("s", &g.run_id, g.evidence_revision, 3)).unwrap();
        assert_eq!(
            cache.get(&pk, "s", &g.run_id, 9, None).unwrap_err(),
            MatchingRunCacheError::RunStale
        );
        assert_eq!(
            cache.get(&pk, "missing", "s:missing", g.evidence_revision, None).unwrap_err(),
            MatchingRunCacheError::RunMissing
        );
    }

    #[test]
    fn evict_session_and_project() {
        let mut cache = MatchingRunCache::new(8, 1024 * 1024);
        let pk = MatchingRunCache::project_key(Some("p"), None);
        let g = cache.begin_acquire(&pk, "tab-a");
        cache.try_install(&pk, g.install_generation, snap("tab-a", &g.run_id, g.evidence_revision, 1)).unwrap();
        let g2 = cache.begin_acquire(&pk, "tab-b");
        cache.try_install(&pk, g2.install_generation, snap("tab-b", &g2.run_id, g2.evidence_revision, 1)).unwrap();
        cache.evict_session(&pk, "tab-a");
        assert_eq!(
            cache.get(&pk, "tab-a", &g.run_id, g.evidence_revision, None).unwrap_err(),
            MatchingRunCacheError::RunMissing
        );
        assert!(cache.get(&pk, "tab-b", &g2.run_id, g2.evidence_revision, None).is_ok());
        cache.evict_project(&pk);
        assert_eq!(
            cache.get(&pk, "tab-b", &g2.run_id, g2.evidence_revision, None).unwrap_err(),
            MatchingRunCacheError::RunMissing
        );
    }

    #[test]
    fn enforces_run_count_lru() {
        let mut cache = MatchingRunCache::new(2, 1024 * 1024);
        let pk = MatchingRunCache::project_key(Some("p"), None);
        let mut first = None;
        for i in 1..=3 {
            let sid = format!("s{i}");
            let minted = cache.begin_acquire(&pk, &sid);
            cache.try_install(&pk, minted.install_generation, snap(&sid, &minted.run_id, minted.evidence_revision, 1)).unwrap();
            if i == 1 {
                cache.age_entry(&pk, "s1", &minted.run_id, 60);
                first = Some(minted);
            }
        }
        assert!(cache.len() <= 2);
        let first = first.unwrap();
        assert_eq!(
            cache.get(&pk, "s1", &first.run_id, first.evidence_revision, None).unwrap_err(),
            MatchingRunCacheError::RunMissing
        );
    }

    #[test]
    fn multi_tab_isolated() {
        let mut cache = MatchingRunCache::default();
        let pk = MatchingRunCache::project_key(Some("p"), None);
        let ga = cache.begin_acquire(&pk, "a");
        let gb = cache.begin_acquire(&pk, "b");
        cache.try_install(&pk, ga.install_generation, snap("a", &ga.run_id, ga.evidence_revision, 1)).unwrap();
        cache.try_install(&pk, gb.install_generation, snap("b", &gb.run_id, gb.evidence_revision, 1)).unwrap();
        cache.evict_session(&pk, "a");
        assert!(cache.get(&pk, "b", &gb.run_id, gb.evidence_revision, None).is_ok());
    }

    #[test]
    fn refuses_oversized_single_snapshot() {
        let mut cache = MatchingRunCache::new(4, 64);
        let pk = MatchingRunCache::project_key(Some("p"), None);
        let minted = cache.begin_acquire(&pk, "s");
        let err = cache
            .try_install(&pk, minted.install_generation, snap("s", &minted.run_id, minted.evidence_revision, 1))
            .unwrap_err();
        assert_eq!(err, MatchingRunCacheError::Oversized);
        assert_eq!(cache.len(), 0);
    }

    #[test]
    fn host_mint_independent_of_semantic() {
        let mut cache = MatchingRunCache::default();
        let pk = MatchingRunCache::project_key(Some("p"), None);
        let a = cache.begin_acquire(&pk, "s");
        let b = cache.begin_acquire(&pk, "s");
        assert_ne!(a.run_id, b.run_id);
        assert_ne!(a.evidence_revision, b.evidence_revision);
        assert_eq!(a.evidence_revision, 1);
        assert_eq!(b.evidence_revision, 2);
    }

    #[test]
    fn project_eviction_cannot_reuse_pending_generation() {
        let mut cache = MatchingRunCache::default();
        let old = cache.begin_acquire("p", "s");
        cache.evict_project("p");
        let new = cache.begin_acquire("p", "s");
        assert_ne!(old.run_id, new.run_id);
        assert_eq!(cache.try_install("p", old.install_generation,
            snap("s", &old.run_id, old.evidence_revision, 1)).unwrap_err(), MatchingRunCacheError::CancelledInstall);
        cache.try_install("p", new.install_generation, snap("s", &new.run_id, new.evidence_revision, 1)).unwrap();
        assert!(cache.pending.is_empty());
    }

    #[test]
    fn mutation_reaccounts_size_and_refuses_oversized_run() {
        let mut cache = MatchingRunCache::new(4, 8192);
        let m = cache.begin_acquire("p", "s");
        cache.try_install("p", m.install_generation, snap("s", &m.run_id, m.evidence_revision, 1)).unwrap();
        let before = cache.total_bytes();
        cache.with_snapshot_mut("p", "s", &m.run_id, m.evidence_revision, None, |s| {
            s.plan.source_ref.push_str(&"x".repeat(128));
            s.evidence_revision += 1;
        }).unwrap();
        assert!(cache.total_bytes() > before);
        assert_eq!(cache.with_snapshot_mut("p", "s", &m.run_id, m.evidence_revision + 1, None, |s| {
            s.plan.source_ref.push_str(&"x".repeat(8192));
        }).unwrap_err(), MatchingRunCacheError::Oversized);
        assert_eq!(cache.total_bytes(), 0);
    }
}
