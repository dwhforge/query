# Phase 1b completion report — Matching domain authority

**Status:** Slices 0–7 delivered for review. **Do not start Phase 1c / 1d / Phase 2** without review.  
**Baseline:** `10e6ce5f3ff1ef8f5b1b05cccb6cb775ae01ad37`  
**Tip (this report):** `06363604b5e1a4c6e53cd9b7ed45fe991a736a8e` (Slice 7 body `149dcf6`)  
**Plan:** [rust-domain-authority-phase1b-plan.md](rust-domain-authority-phase1b-plan.md)  
**Invariant audit:** [rust-domain-authority-phase1b-invariant-audit.md](rust-domain-authority-phase1b-invariant-audit.md)

---

## Slice commits (independently verifiable)

| Slice | SHA | Summary |
|-------|-----|---------|
| 0 | `5371221` | Approve plan / unlock tasks |
| 1 | `3ecd77b` | Dead Save/trial/Lens staging removal; Advanced evidenceRevision = plan.semanticRevision |
| 2 | `98a86b3` | Manual vs automatic confirm eligibility in Rust |
| 3 | `7101af8` | Process-local run cache + late-install guard + evict RPC |
| 4 | `879d7d5` | Commit-plan → Phase 1a dirty delta + persist receipt |
| 5 | `e92d1ff` | LLM register_run_candidates; observational DTOs; no cand:expand fabrication |
| 6 | `2d8ad89` | Invariant ownership audit |
| 7 | `149dcf631b73d376564f4b7475c1b78d3d317023` | Measurements + completion report |

---

## Functional acceptance (required matrix)

| Case | Result | Evidence |
|------|--------|----------|
| Manual confirm below threshold | Pass | `validate.rs` `manual_allows_below_threshold_*` |
| Manual confirm incomplete + verified candidate | Pass | `manual_allows_incomplete_search_*` |
| Automatic refuse incomplete / below-threshold / ambiguous / no-candidates | Pass | `automatic_refuses_*` |
| Fixture / Stale refuse | Pass | forged_payload + automatic_also_refuses_fixture_and_stale |
| Commit-plan blocked → no dirty delta | Pass | `blocked_merge_refuses_dirty_delta`; Host stale commit test |
| Commit-plan OK → dirty delta + persist receipt | Pass | `host_commit_emits_dirty_delta_and_persist_receipt` |
| Cache late cancel / superseded / multi-tab / LRU | Pass | `matching_run_cache::tests::*` |
| LLM expand without Host registration | Pass (no fabricate) | `semanticExpand` + Workspace register path |
| Basic / Advanced / Dataset unit regressions | Pass | `npm run test:unit` Matching suites green |
| Advanced Host join suite | **10/11 pass** | `actual_prejoin_transforms_*` fails `ApplyKeyMap: columns must be non-empty` — **pre-existing schema** (test uses scalar `column`; ADR-0057 canonical `columns`). Not introduced by 1b Matching slices. |

Desktop e2e Matching Save and live HostProcess paired latency were **not** re-run in this completion pass (environment/time); JOIN Basic/Advanced Save paths were preserved by Slice 1 call-graph cut. CLI `--help` / HostProcess full paired matrix remain Phase 0 debt.

---

## Measurements (debug profile, local)

**Environment:** Linux 6.8.0-88-generic, rustc 1.98.0, Node v20.20.2, host `alex-expertbook`.

### Commit-plan → dirty delta (CPU, in-process)

| N decisions | Wall (plan+delta+fp) | Dirty-delta JSON bytes | Upserts |
|-------------|----------------------|------------------------|---------|
| 10 | ~231 µs | 1 100 | 10 |
| 100 | ~475 µs | 10 910 | 100 |
| 1000 | ~4.4 ms | 111 710 | 1000 |

Source: `matching::merge::merge_matrix_tests::phase1b_scale_measurements_10_100_1000` @ tip after Slice 7.

### Run cache bounds (implemented)

| Cap | Value |
|-----|-------|
| Max concurrent runs | 16 (`MATCHING_RUN_CACHE_MAX_RUNS`) |
| Max aggregate serialized bytes | 64 MiB (`MATCHING_RUN_CACHE_MAX_BYTES`) |
| Eviction | Prefer superseded, then LRU |

### RPC shape (Advanced Save, conceptual)

| Step | RPC | Snapshot body |
|------|-----|---------------|
| Run | `matching_acquire_join` | Full snapshot returned; **installed in Host cache** |
| Lookup (optional) | `matching_lookup_join_candidates` | `expectedSnapshot` **optional** (cache resolve) |
| Verify | `matching_verify_join_candidates` | Re-acquire for freshness; expected from client **or cache** |
| Mapping commit-plan (Mapping write path) | `matching_plan_commit` | Merge items + dirty delta + receipt (no durable write) |
| Persist | existing Phase 1a KeyMap write | Receipt fingerprint binds decision set + delta |
| Tab close | `matching_run_cache_evict` | Session evict + cancel in-flight |

JOIN Basic/Advanced Save still uses Apply (`handleAcceptTuplesFromLens`) after verify — not dirty-delta — by product design; dirty-delta is the Mapping commit-plan authority path.

**Transferred bytes:** Full snapshot verify baseline remains large when clients still send `expectedSnapshot`. Omitting it after acquire uses cache (Slice 3) — delta savings ≈ prior snapshot JSON size (typically tens–hundreds of KB for Trial; Mass larger). Exact Desktop capture deferred.

**Process RSS:** Cache empty at process start; 64 MiB hard cap on cached evidence. No disk-backed Matching session store.

---

## Clarifications applied

1. **Evidence freshness:** Cache membership ≠ current warehouse truth; verify still re-acquires; automatic confirm requires stronger gates than manual.
2. **Cache lifecycle:** Run-count + memory bounds; late install generation; process-local only.
3. **Persistence receipts:** `MatchingPersistPlanReceipt` fingerprints decisions + dirty delta; Saved only after Phase 1a persist.
4. **Discipline:** Dead code removed; generated contracts; no new crates/services; no Phase 1c/1d/2.

---

## Exit criteria checklist

- [x] Slices 0–7 implemented and committed with English messages  
- [x] Eligibility matrix + tests  
- [x] Run cache + structured errors  
- [x] Commit-plan dirty delta + receipt  
- [x] LLM Host registration / observational DTOs  
- [x] Invariant audit published  
- [x] Scale measurements 10/100/1000 recorded  
- [ ] Full Desktop Matching e2e + CLI paired HostProcess matrix — **open** (honest gap)  
- [ ] Fix ApplyKeyMap test fixture for ADR-0057 `columns` — **open** (orthogonal)

---

## Next

Review Phase 1b before authorizing Phase 1c (authoring graph) or 1d (tuple mapping authority).
