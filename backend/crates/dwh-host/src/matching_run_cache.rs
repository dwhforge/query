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

/// Concurrent cached runs (Trial/Mass multi-tab). Evict LRU beyond this.
pub const MATCHING_RUN_CACHE_MAX_RUNS: usize = 16;
/// Aggregate serialized snapshot budget. Evict LRU when exceeded.
pub const MATCHING_RUN_CACHE_MAX_BYTES: usize = 64 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchingRunCacheError {
    RunMissing,
    RunStale,
    RunSuperseded,
    ProjectMismatch,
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
            Self::ProjectMismatch => "project_mismatch",
            Self::CancelledInstall => "run_install_cancelled",
            Self::Oversized => "run_oversized",
        }
    }

    pub fn into_host_error(self) -> HostError {
        HostError::validation(format!("{}: matching run cache", self.code()))
    }
}

#[derive(Debug, Clone)]
struct CacheEntry {
    project_key: String,
    session_id: String,
    run_id: String,
    evidence_revision: u64,
    semantic_revision: u64,
    snapshot: MatchingJoinSnapshot,
    approx_bytes: usize,
    #[allow(dead_code)] // retained for diagnostics / future install-audit APIs
    install_generation: u64,
    superseded: bool,
    last_used: Instant,
}

#[derive(Debug, Default)]
struct SessionGate {
    /// Bumped on cancel / close / semantic invalidate — late installs must match.
    install_generation: u64,
    /// Host-minted run sequence (independent of wall-clock / client).
    run_seq: u64,
    /// Host-minted evidence generation (independent of plan.semantic_revision).
    evidence_seq: u64,
}

/// Result of begin_acquire: Host-owned identity + install gate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MintedAcquire {
    pub run_id: String,
    pub evidence_revision: u64,
    pub install_generation: u64,
}

#[derive(Debug, Clone)]
struct BasicCacheEntry {
    project_key: String,
    session_id: String,
    run_id: String,
    evidence_revision: u64,
    report: JoinTupleReport,
    approx_bytes: usize,
    superseded: bool,
    last_used: Instant,
}

/// Process-local evidence cache. Thread-safe via outer Mutex on HostState.
#[derive(Debug)]
pub struct MatchingRunCache {
    entries: HashMap<String, CacheEntry>,
    basic_entries: HashMap<String, BasicCacheEntry>,
    sessions: HashMap<String, SessionGate>,
    max_runs: usize,
    max_bytes: usize,
    total_bytes: usize,
}

impl Default for MatchingRunCache {
    fn default() -> Self {
        Self::new(MATCHING_RUN_CACHE_MAX_RUNS, MATCHING_RUN_CACHE_MAX_BYTES)
    }
}

impl MatchingRunCache {
    pub fn new(max_runs: usize, max_bytes: usize) -> Self {
        Self {
            entries: HashMap::new(),
            basic_entries: HashMap::new(),
            sessions: HashMap::new(),
            max_runs: max_runs.max(1),
            max_bytes: max_bytes.max(1),
            total_bytes: 0,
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

    fn entry_key(project_key: &str, session_id: &str, run_id: &str) -> String {
        format!("{project_key}\0{session_id}\0{run_id}")
    }

    fn session_key(project_key: &str, session_id: &str) -> String {
        format!("{project_key}\0{session_id}")
    }

    /// Reserve an install generation and mint Host-owned run identity.
    /// Late results must present the same install_generation or are discarded.
    pub fn begin_acquire(&mut self, project_key: &str, session_id: &str) -> MintedAcquire {
        let sk = Self::session_key(project_key, session_id);
        let gate = self.sessions.entry(sk).or_default();
        gate.install_generation = gate.install_generation.saturating_add(1).max(1);
        gate.run_seq = gate.run_seq.saturating_add(1).max(1);
        gate.evidence_seq = gate.evidence_seq.saturating_add(1).max(1);
        MintedAcquire {
            run_id: format!("{session_id}:{}", gate.run_seq),
            evidence_revision: gate.evidence_seq,
            install_generation: gate.install_generation,
        }
    }

    /// Install-generation only (Basic install after fuzzy suggest already minted).
    pub fn begin_install_only(&mut self, project_key: &str, session_id: &str) -> u64 {
        let sk = Self::session_key(project_key, session_id);
        let gate = self.sessions.entry(sk).or_default();
        gate.install_generation = gate.install_generation.saturating_add(1).max(1);
        gate.install_generation
    }

    /// Mint identity without starting an Advanced acquire (Basic producer).
    pub fn mint_identity(&mut self, project_key: &str, session_id: &str) -> (String, u64) {
        let sk = Self::session_key(project_key, session_id);
        let gate = self.sessions.entry(sk).or_default();
        gate.run_seq = gate.run_seq.saturating_add(1).max(1);
        gate.evidence_seq = gate.evidence_seq.saturating_add(1).max(1);
        (
            format!("{session_id}:{}", gate.run_seq),
            gate.evidence_seq,
        )
    }

    /// Cancel in-flight acquire for a session — bumps generation so late install fails.
    pub fn cancel_acquire(&mut self, project_key: &str, session_id: &str) {
        let sk = Self::session_key(project_key, session_id);
        let gate = self.sessions.entry(sk).or_default();
        gate.install_generation = gate.install_generation.saturating_add(1).max(1);
    }

    /// Invalidate all runs for a session (plan semantic change or tab close).
    pub fn evict_session(&mut self, project_key: &str, session_id: &str) {
        self.cancel_acquire(project_key, session_id);
        let doomed: Vec<String> = self
            .entries
            .iter()
            .filter(|(_, e)| e.project_key == project_key && e.session_id == session_id)
            .map(|(k, _)| k.clone())
            .collect();
        for k in doomed {
            self.remove_key(&k);
        }
        let doomed_b: Vec<String> = self
            .basic_entries
            .iter()
            .filter(|(_, e)| e.project_key == project_key && e.session_id == session_id)
            .map(|(k, _)| k.clone())
            .collect();
        for k in doomed_b {
            self.remove_basic_key(&k);
        }
    }

    /// Project close / replace — drop every run for that project identity.
    pub fn evict_project(&mut self, project_key: &str) {
        let doomed: Vec<String> = self
            .entries
            .iter()
            .filter(|(_, e)| e.project_key == project_key)
            .map(|(k, _)| k.clone())
            .collect();
        for k in doomed {
            self.remove_key(&k);
        }
        let doomed_b: Vec<String> = self
            .basic_entries
            .iter()
            .filter(|(_, e)| e.project_key == project_key)
            .map(|(k, _)| k.clone())
            .collect();
        for k in doomed_b {
            self.remove_basic_key(&k);
        }
        self.sessions.retain(|k, _| !k.starts_with(&format!("{project_key}\0")));
    }

    /// Install Basic JoinTupleReport evidence under Host-minted identity.
    pub fn try_install_basic(
        &mut self,
        project_key: &str,
        session_id: &str,
        run_id: &str,
        evidence_revision: u64,
        report: JoinTupleReport,
    ) -> Result<(), MatchingRunCacheError> {
        let approx_bytes = serde_json::to_vec(&report).map(|v| v.len()).unwrap_or(4096);
        if approx_bytes > self.max_bytes {
            return Err(MatchingRunCacheError::Oversized);
        }
        let key = Self::entry_key(project_key, session_id, run_id);
        if let Some(old) = self.basic_entries.remove(&key) {
            self.total_bytes = self.total_bytes.saturating_sub(old.approx_bytes);
        }
        for e in self.basic_entries.values_mut() {
            if e.project_key == project_key && e.session_id == session_id && e.run_id != run_id {
                e.superseded = true;
            }
        }
        self.basic_entries.insert(
            key,
            BasicCacheEntry {
                project_key: project_key.to_string(),
                session_id: session_id.to_string(),
                run_id: run_id.to_string(),
                evidence_revision,
                report,
                approx_bytes,
                superseded: false,
                last_used: Instant::now(),
            },
        );
        self.total_bytes = self.total_bytes.saturating_add(approx_bytes);
        self.enforce_bounds();
        Ok(())
    }

    pub fn get_basic(
        &mut self,
        project_key: &str,
        session_id: &str,
        run_id: &str,
        evidence_revision: u64,
    ) -> Result<JoinTupleReport, MatchingRunCacheError> {
        let key = Self::entry_key(project_key, session_id, run_id);
        let entry = self
            .basic_entries
            .get_mut(&key)
            .ok_or(MatchingRunCacheError::RunMissing)?;
        if entry.project_key != project_key {
            return Err(MatchingRunCacheError::ProjectMismatch);
        }
        if entry.superseded {
            return Err(MatchingRunCacheError::RunSuperseded);
        }
        if entry.evidence_revision != evidence_revision {
            return Err(MatchingRunCacheError::RunStale);
        }
        entry.last_used = Instant::now();
        Ok(entry.report.clone())
    }

    /// Mark prior runs for the session superseded when a new run is installed.
    fn mark_session_superseded(&mut self, project_key: &str, session_id: &str, keep_run_id: &str) {
        for e in self.entries.values_mut() {
            if e.project_key == project_key && e.session_id == session_id && e.run_id != keep_run_id {
                e.superseded = true;
            }
        }
    }

    /// Install after successful acquire. Refuses cancelled / superseded generations
    /// and snapshots that exceed the aggregate serialized-size budget alone.
    pub fn try_install(
        &mut self,
        project_key: &str,
        install_generation: u64,
        snapshot: MatchingJoinSnapshot,
    ) -> Result<(), MatchingRunCacheError> {
        let sk = Self::session_key(project_key, &snapshot.session_id);
        let current = self.sessions.get(&sk).map(|g| g.install_generation).unwrap_or(0);
        if install_generation == 0 || install_generation != current {
            return Err(MatchingRunCacheError::CancelledInstall);
        }
        let approx_bytes = serde_json::to_vec(&snapshot).map(|v| v.len()).unwrap_or(4096);
        if approx_bytes > self.max_bytes {
            return Err(MatchingRunCacheError::Oversized);
        }
        let key = Self::entry_key(project_key, &snapshot.session_id, &snapshot.run_id);
        if let Some(old) = self.entries.remove(&key) {
            self.total_bytes = self.total_bytes.saturating_sub(old.approx_bytes);
        }
        self.mark_session_superseded(project_key, &snapshot.session_id, &snapshot.run_id);
        let entry = CacheEntry {
            project_key: project_key.to_string(),
            session_id: snapshot.session_id.clone(),
            run_id: snapshot.run_id.clone(),
            evidence_revision: snapshot.evidence_revision,
            semantic_revision: snapshot.plan.semantic_revision,
            snapshot,
            approx_bytes,
            install_generation,
            superseded: false,
            last_used: Instant::now(),
        };
        self.total_bytes = self.total_bytes.saturating_add(approx_bytes);
        self.entries.insert(key, entry);
        self.enforce_bounds();
        Ok(())
    }

    /// Borrow cached snapshot without cloning the full body (lookup helpers).
    pub fn with_snapshot<R>(
        &mut self,
        project_key: &str,
        session_id: &str,
        run_id: &str,
        evidence_revision: u64,
        expected_semantic_revision: Option<u64>,
        f: impl FnOnce(&MatchingJoinSnapshot) -> R,
    ) -> Result<R, MatchingRunCacheError> {
        self.with_snapshot_mut(
            project_key,
            session_id,
            run_id,
            evidence_revision,
            expected_semantic_revision,
            |snap| f(snap),
        )
    }

    /// Mutate cached Advanced snapshot in place (registration / lookup allowlist).
    pub fn with_snapshot_mut<R>(
        &mut self,
        project_key: &str,
        session_id: &str,
        run_id: &str,
        evidence_revision: u64,
        expected_semantic_revision: Option<u64>,
        f: impl FnOnce(&mut MatchingJoinSnapshot) -> R,
    ) -> Result<R, MatchingRunCacheError> {
        let key = Self::entry_key(project_key, session_id, run_id);
        let entry = self.entries.get_mut(&key).ok_or(MatchingRunCacheError::RunMissing)?;
        if entry.project_key != project_key {
            return Err(MatchingRunCacheError::ProjectMismatch);
        }
        if entry.superseded {
            return Err(MatchingRunCacheError::RunSuperseded);
        }
        if entry.evidence_revision != evidence_revision {
            return Err(MatchingRunCacheError::RunStale);
        }
        if let Some(sem) = expected_semantic_revision {
            if entry.semantic_revision != sem {
                return Err(MatchingRunCacheError::RunStale);
            }
        }
        entry.last_used = Instant::now();
        let out = f(&mut entry.snapshot);
        // Keep entry.evidence_revision aligned with snapshot (registration may bump).
        entry.evidence_revision = entry.snapshot.evidence_revision;
        entry.approx_bytes = serde_json::to_vec(&entry.snapshot)
            .map(|v| v.len())
            .unwrap_or(entry.approx_bytes);
        Ok(out)
    }

    pub fn get(
        &mut self,
        project_key: &str,
        session_id: &str,
        run_id: &str,
        evidence_revision: u64,
        expected_semantic_revision: Option<u64>,
    ) -> Result<MatchingJoinSnapshot, MatchingRunCacheError> {
        let key = Self::entry_key(project_key, session_id, run_id);
        let entry = self.entries.get_mut(&key).ok_or(MatchingRunCacheError::RunMissing)?;
        if entry.project_key != project_key {
            return Err(MatchingRunCacheError::ProjectMismatch);
        }
        if entry.superseded {
            return Err(MatchingRunCacheError::RunSuperseded);
        }
        if entry.evidence_revision != evidence_revision {
            return Err(MatchingRunCacheError::RunStale);
        }
        if let Some(sem) = expected_semantic_revision {
            if entry.semantic_revision != sem {
                return Err(MatchingRunCacheError::RunStale);
            }
        }
        entry.last_used = Instant::now();
        Ok(entry.snapshot.clone())
    }

    pub fn len(&self) -> usize {
        self.entries.len() + self.basic_entries.len()
    }

    pub fn total_bytes(&self) -> usize {
        self.total_bytes
    }

    fn remove_key(&mut self, key: &str) {
        if let Some(old) = self.entries.remove(key) {
            self.total_bytes = self.total_bytes.saturating_sub(old.approx_bytes);
        }
    }

    fn remove_basic_key(&mut self, key: &str) {
        if let Some(old) = self.basic_entries.remove(key) {
            self.total_bytes = self.total_bytes.saturating_sub(old.approx_bytes);
        }
    }

    fn enforce_bounds(&mut self) {
        while self.len() > self.max_runs || self.total_bytes > self.max_bytes {
            let adv = self
                .entries
                .iter()
                .map(|(k, e)| (k.clone(), e.superseded, e.last_used, false));
            let basic = self
                .basic_entries
                .iter()
                .map(|(k, e)| (k.clone(), e.superseded, e.last_used, true));
            let victim = adv
                .chain(basic)
                .min_by_key(|(_, superseded, last_used, _)| (!superseded, *last_used))
                .map(|(k, _, _, is_basic)| (k, is_basic));
            match victim {
                Some((k, true)) => self.remove_basic_key(&k),
                Some((k, false)) => self.remove_key(&k),
                None => break,
            }
        }
    }

    /// Test helper: age an entry's last_used.
    #[cfg(test)]
    fn age_entry(&mut self, project_key: &str, session_id: &str, run_id: &str, ago_secs: u64) {
        let key = Self::entry_key(project_key, session_id, run_id);
        if let Some(e) = self.entries.get_mut(&key) {
            e.last_used = Instant::now()
                .checked_sub(std::time::Duration::from_secs(ago_secs))
                .unwrap_or_else(Instant::now);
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
            cache.get(&pk, "s", "s:missing", g.evidence_revision, None).unwrap_err(),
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
}
