//! Typed Host command handlers bound by [`crate::command_registry`].
//!
//! Keep domain logic in `commands::*` / `dwh-pipeline` / `dwh-engine`. This module
//! only adapts `HostState` + request DTOs → typed responses (ADR-0056). Every public
//! command has exactly one handler here; `HostState::dispatch` has no legacy arms.
//!
//! Locking: handlers that need DuckDB take `state.db()` themselves. Handlers that are
//! catalog `db_free` must never wait on it (`join_prepare_status` only `try_lock`s).

use crate::api::{self, HostState};
use crate::command_catalog;
use crate::commands;
use crate::commands::matching::{
    MatchingAcquireJoinArgs, MatchingDatasetPageArgs, MatchingJoinLookupResult,
    MatchingJoinSnapshot, MatchingJoinVerified, MatchingProgressArgs, MatchingProgressListArgs,
    MatchingPublishSourceArgs,
};
use crate::connections_io;
use crate::dbt_setup;
use crate::dto::{EmptyArgs, GraphProjectArgs, HostApiInfo};
use crate::error::{HostError, RpcError};
use crate::resource_gate::ResourceKind;
use crate::settings_io::{self, AppSettings};
use crate::wire_dto::*;
use dwh_engine::{
    blame_unmatched_key as run_blame_unmatched_key, checkpoint_dataset_matching,
    checkpoint_paused_dataset_matching, restore_paused_dataset_matching, discard_paused_dataset_matching,
    clear_join_prepare as run_clear_join_prepare, compare_dataset_matching,
    dataset_matching_approved_page, dataset_matching_candidates, dataset_matching_confirm_unambiguous,
    dataset_matching_decide, dataset_matching_page, dataset_matching_review_stats,
    describe_postgres_object as run_describe_postgres_object,
    describe_workspace as run_describe_workspace, drop_dataset_matching_run,
    ensure_join_sides_materialized as run_ensure_join_sides, estimate_dataset_matching,
    evaluate_dataset_matching, start_progressive_dataset_matching,
    advance_progressive_dataset_matching, explain_join_key as run_explain_join_key,
    explain_join_rows as run_explain_join_rows, join_diagnostics as run_join_diagnostics,
    join_key_page as run_join_key_page,
    join_key_fuzzy_suggest_with_tuple as run_join_key_fuzzy_suggest_with_tuple,
    join_key_near_miss as run_join_key_near_miss, join_prepare_status as run_join_prepare_status,
    list_matching_progress, list_postgres_objects as run_list_postgres_objects,
    matching_publication_history, prepare_join_inputs_with_progress as run_prepare_join_inputs,
    prepare_workspace as run_prepare_workspace, preview_pipeline as run_preview_steps,
    preview_prepared_join_side_filtered as run_preview_prepared_join_side_filtered,
    preview_workspace_limited as run_preview_workspace_limited, publish_confirmed_source,
    restore_dataset_matching, set_prepare_progress,
    test_postgres_connection as run_test_postgres_connection, BlameUnmatchedKeyResult,
    DatasetApprovedMappingPage, DatasetMatchingComparison, DatasetMatchingEstimate,
    DatasetMatchingPage, DatasetMatchingProgress, DatasetMatchingRun, DatasetReviewRequest, DatasetReviewStats,
    ExplainJoinKeyResult, ExplainJoinRowsResult, JoinDiagnostics, JoinKeyPage, JoinKeyFuzzySuggest,
    JoinKeyNearMiss, JoinPrepareProgress, JoinPrepareResult, JoinPrepareStatus,
    JoinTupleReport, KeyMapReadResult, KeyMapWriteResult, MatchingCheckpoint,
    MatchingPausedRestore, MatchingProgressSummary, MatchingPublicationHistoryRow, MatchingPublicationReceipt,
    MatchingRetrieveRequest, PostgresColumn, PostgresObject, PreviewResult, PREVIEW_SAMPLE_LIMIT,
};
use dwh_pipeline::{
    dbt_build_with_env, dbt_env_from_connections, dbt_parse_with_env, copy_referenced_object,
    list_export_tree as walk_export_tree, make_project_reference,
    preview_dbt_model_sql_with_seeds_and_sources, push_key_map_to_export, reference_consumers,
    reference_statuses, refresh_reference, relink_reference, remove_key_map_from_export,
    resolve_dbt_bin, sync_key_maps_from_export, CopiedObject, DbtProducer, DbtTarget,
    ExecutionEngine, ExportResult, KeyMapSyncResult, PreviewDbtModel, ProjectReference,
    ReferenceStatus, ResolveInput, ResolveKind, TransformationStep, WarehouseDialect, Workspace,
};
use dwh_pipeline::graph_authoring::GraphProjection;
use dwh_pipeline::pg_import::{source_write_refusal, MappingKeyDiagnosis, PgImportOutcome};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

type R<T> = Result<T, RpcError>;

// ---------------------------------------------------------------------------
// Graph / progress / cancel / API handshake
// ---------------------------------------------------------------------------

pub fn graph_project(_state: &HostState, a: GraphProjectArgs) -> R<GraphProjection> {
    Ok(dwh_pipeline::graph_authoring::project_graph_with_basis(
        &a.workspace,
        a.include_query_maps,
        &a.reverse_roots,
        &a.upstream_roots,
        &a.basis_roots,
    ))
}

pub fn join_prepare_progress(state: &HostState, _args: EmptyArgs) -> R<JoinPrepareProgress> {
    Ok(state.join_prep_progress_snapshot())
}

pub fn cancel_running_query(state: &HostState, _args: EmptyArgs) -> R<bool> {
    state.interrupt_running_query();
    Ok(true)
}

pub fn host_api_info(_state: &HostState, _args: EmptyArgs) -> R<HostApiInfo> {
    Ok(HostApiInfo {
        rpc_protocol_version: crate::dto::HOST_RPC_PROTOCOL_VERSION,
        api_fingerprint: command_catalog::api_fingerprint().to_string(),
        project_format_version: dwh_pipeline::PROJECT_FORMAT_VERSION,
        commands: command_catalog::commands()
            .map(|c| c.name.to_string())
            .collect(),
    })
}

/// Must not *wait* on `db` — a blocked status poll stalls the accept loop so Cancel never
/// gets read. `try_lock`: if prepare holds db, report "not ready" (UI polls
/// `join_prepare_progress`).
pub fn join_prepare_status(state: &HostState, a: JoinDiagArgs) -> R<JoinPrepareStatus> {
    let sources = a.sources.unwrap_or_default();
    let conns = a.connections.unwrap_or_default();
    let (ws, sources) = api::lower_focused(
        &a.workspace,
        &a.host_query_id,
        &sources,
        &conns,
        a.project_file.as_deref(),
        a.project_uid.as_deref(),
        &a.references,
        &a.connection_bindings,
        a.execution_engine,
    )?;
    Ok(match state.db.try_lock() {
        Ok(db) => run_join_prepare_status(
            &db,
            &ws,
            &sources,
            &conns,
            &a.host_query_id,
            a.join_step_index,
        ),
        Err(_) => JoinPrepareStatus {
            prepared: false,
            fingerprint: None,
            host_query_id: None,
            join_step_index: None,
            left_rows: None,
            right_rows: None,
            left_expensive: None,
            right_expensive: None,
            left_materialized: None,
            right_materialized: None,
            stale: false,
        },
    })
}

// ---------------------------------------------------------------------------
// LLM
// ---------------------------------------------------------------------------

fn llm_public(settings: &AppSettings) -> LlmPublicConfig {
    LlmPublicConfig {
        base_url: settings.llm.base_url.clone(),
        model: settings.llm.model.clone(),
        api_key_set: !settings.llm.api_key.trim().is_empty(),
    }
}

pub fn get_llm_config(_state: &HostState, _args: EmptyArgs) -> R<LlmPublicConfig> {
    Ok(llm_public(&settings_io::load_settings()?))
}

pub fn set_llm_config(_state: &HostState, a: SetLlmArgs) -> R<LlmPublicConfig> {
    let mut settings = settings_io::load_settings()?;
    let base = a.base_url.trim().trim_end_matches('/').to_string();
    if !(base.starts_with("https://") || base.starts_with("http://")) {
        return Err(RpcError::validation("llm.base_url must start with http:// or https://"));
    }
    settings.llm.base_url = base;
    settings.llm.model = a.model.trim().to_string();
    if a.clear_api_key {
        settings.llm.api_key.clear();
    } else if let Some(key) = a.api_key {
        let key = key.trim();
        if !key.is_empty() {
            settings.llm.api_key = key.to_string();
        }
    }
    settings_io::save_settings(&settings)?;
    Ok(llm_public(&settings))
}

pub fn llm_chat(_state: &HostState, a: LlmChatArgs) -> R<LlmChatResult> {
    let settings = settings_io::load_settings()?;
    let content = crate::llm::complete_chat(&settings.llm, &a.messages)?;
    Ok(LlmChatResult { content })
}

// ---------------------------------------------------------------------------
// Matching (non-heavy gates; ADR-0044 — pure validation/merge, no DuckDB)
// ---------------------------------------------------------------------------

pub fn matching_caps(_state: &HostState, _args: EmptyArgs) -> R<commands::matching::MatchingCapsDto> {
    commands::matching::matching_caps()
}

pub fn matching_retrieve(
    _state: &HostState,
    a: MatchingRetrieveRequest,
) -> R<dwh_engine::MatchingRetrieveResult> {
    commands::matching::matching_retrieve_cmd(a)
}

pub fn matching_accept_draft(
    _state: &HostState,
    a: commands::matching::MatchingDraftAcceptArgs,
) -> R<commands::matching::MatchingDraftAcceptResult> {
    commands::matching::matching_accept_draft(a)
}

pub fn matching_plan_commit(
    _state: &HostState,
    a: commands::matching::MatchingPlanCommitArgs,
) -> R<commands::matching::MatchingPlanCommitResult> {
    commands::matching::matching_plan_commit(a)
}

pub fn matching_validate_llm_intake(
    _state: &HostState,
    a: commands::matching::MatchingLlmIntakeArgs,
) -> R<dwh_engine::MatchingCandidate> {
    commands::matching::matching_validate_llm_intake(a)
}

pub fn matching_authorize_join_save(
    state: &HostState,
    a: commands::matching::MatchingAuthorizeJoinSaveArgs,
) -> R<commands::matching::MatchingAuthorizeJoinSaveResult> {
    let mut cache = state.matching_cache()?;
    commands::matching::matching_authorize_join_save(&mut cache, a)
}

pub fn matching_authorize_basic_save(
    state: &HostState,
    a: commands::matching::MatchingAuthorizeBasicSaveArgs,
) -> R<commands::matching::MatchingAuthorizeJoinSaveResult> {
    let mut cache = state.matching_cache()?;
    commands::matching::matching_authorize_basic_save(&mut cache, a)
}

pub fn matching_auto_eligible(
    state: &HostState,
    a: commands::matching::MatchingAutoEligibleArgs,
) -> R<commands::matching::MatchingAutoEligibleResult> {
    let mut cache = state.matching_cache()?;
    commands::matching::matching_auto_eligible(&mut cache, a)
}

pub fn matching_basic_auto_eligible(
    state: &HostState,
    a: commands::matching::MatchingBasicAutoEligibleArgs,
) -> R<commands::matching::MatchingAutoEligibleResult> {
    let mut cache = state.matching_cache()?;
    commands::matching::matching_basic_auto_eligible(&mut cache, a)
}

pub fn matching_run_cache_evict(
    state: &HostState,
    a: commands::matching::MatchingRunCacheEvictArgs,
) -> R<commands::matching::MatchingRunCacheEvictResult> {
    let mut cache = state.matching_cache()?;
    commands::matching::matching_run_cache_evict(&mut cache, a)
}

pub fn matching_register_run_candidates(
    state: &HostState,
    a: commands::matching::MatchingRegisterRunCandidatesArgs,
) -> R<commands::matching::MatchingRegisterRunCandidatesResult> {
    let mut cache = state.matching_cache()?;
    commands::matching::matching_register_run_candidates(&mut cache, a)
}

// ---------------------------------------------------------------------------
// Heavy: preview lane
// ---------------------------------------------------------------------------

fn cached_preview(state: &HostState, key: u64) -> Option<PreviewResult> {
    serde_json::from_value(state.preview_cache_get(key)?).ok()
}

fn store_preview(state: &HostState, key: u64, out: &PreviewResult) {
    if let Ok(val) = serde_json::to_value(out) {
        state.preview_cache_put(key, val);
    }
}

pub fn preview_pipeline(state: &HostState, a: PreviewArgs) -> R<PreviewResult> {
    let steps = a.steps.ok_or_else(|| RpcError::validation("preview_pipeline: missing steps"))?;
    let conns = a.connections.unwrap_or_default();
    let steps_v = serde_json::to_value(&steps).unwrap_or(Value::Null);
    let conns_v = serde_json::to_value(&conns).unwrap_or(Value::Null);
    let key = api::fingerprint_json(&[&Value::String("pipeline".into()), &steps_v, &conns_v]);
    if let Some(hit) = cached_preview(state, key) {
        return Ok(hit);
    }
    let out = {
        let db = state.db()?;
        run_preview_steps(&db, &steps, &conns).map_err(RpcError::from_preview_engine)?
    };
    store_preview(state, key, &out);
    Ok(out)
}

pub fn preview_workspace(state: &HostState, a: PreviewArgs) -> R<PreviewResult> {
    let ws = a.workspace.ok_or_else(|| RpcError::validation("preview_workspace: missing workspace"))?;
    let conns = a.connections.unwrap_or_default();
    let sources = a.sources.unwrap_or_default();
    let row_limit = if a.full_preview {
        None
    } else {
        Some(a.row_limit.unwrap_or(PREVIEW_SAMPLE_LIMIT))
    };
    let lowered = api::lower_for_operation(
        &ws,
        &sources,
        &conns,
        a.project_file.as_deref(),
        a.project_uid.as_deref(),
        &a.references,
        &a.connection_bindings,
        a.execution_engine,
        ResolveKind::Preview,
        Vec::new(),
    )?;
    let (ws, sources) = (lowered.workspace, lowered.sources);
    let ws_v = serde_json::to_value(&ws).unwrap_or(Value::Null);
    let conns_v = serde_json::to_value(&conns).unwrap_or(Value::Null);
    let sources_v = serde_json::to_value(&sources).unwrap_or(Value::Null);
    let limit_v = match row_limit {
        None => Value::String("full".into()),
        Some(n) => Value::Number(n.into()),
    };
    let key = api::fingerprint_json(&[
        &Value::String("workspace".into()),
        &ws_v,
        &conns_v,
        &sources_v,
        &limit_v,
    ]);
    if let Some(hit) = cached_preview(state, key) {
        return Ok(hit);
    }
    let out = {
        let db = state.db()?;
        run_preview_workspace_limited(&db, &ws, &conns, &sources, row_limit)
            .map_err(RpcError::from_preview_engine)?
    };
    store_preview(state, key, &out);
    Ok(out)
}

pub fn describe_workspace(state: &HostState, a: PreviewArgs) -> R<PreviewResult> {
    let ws = a.workspace.ok_or_else(|| RpcError::validation("describe_workspace: missing workspace"))?;
    let conns = a.connections.unwrap_or_default();
    let sources = a.sources.unwrap_or_default();
    let lowered = api::lower_for_operation(
        &ws,
        &sources,
        &conns,
        a.project_file.as_deref(),
        a.project_uid.as_deref(),
        &a.references,
        &a.connection_bindings,
        a.execution_engine,
        ResolveKind::Preview,
        Vec::new(),
    )?;
    let (ws, sources) = (lowered.workspace, lowered.sources);
    let ws_v = serde_json::to_value(&ws).unwrap_or(Value::Null);
    let conns_v = serde_json::to_value(&conns).unwrap_or(Value::Null);
    let sources_v = serde_json::to_value(&sources).unwrap_or(Value::Null);
    let key = api::fingerprint_json(&[&Value::String("describe".into()), &ws_v, &conns_v, &sources_v]);
    if let Some(hit) = cached_preview(state, key) {
        return Ok(hit);
    }
    let out = {
        let db = state.db()?;
        run_describe_workspace(&db, &ws, &conns, &sources).map_err(RpcError::from_preview_engine)?
    };
    store_preview(state, key, &out);
    Ok(out)
}

// ---------------------------------------------------------------------------
// Heavy: Join Lens / prepare
// ---------------------------------------------------------------------------

/// Lower the focused host query for a Join Lens RPC.
macro_rules! lower_join {
    ($a:expr, $query_id:expr, $sources:expr, $conns:expr) => {
        api::lower_focused(
            &$a.workspace,
            $query_id,
            $sources,
            $conns,
            $a.project_file.as_deref(),
            $a.project_uid.as_deref(),
            &$a.references,
            &$a.connection_bindings,
            $a.execution_engine,
        )
    };
}

pub fn prepare_join_inputs(state: &HostState, a: JoinDiagArgs) -> R<JoinPrepareResult> {
    let db = state.db()?;
    let conns = a.connections.clone().unwrap_or_default();
    let sources = a.sources.clone().unwrap_or_default();
    let (ws, sources) = lower_join!(a, &a.host_query_id, &sources, &conns)?;
    Ok(run_prepare_join_inputs(
        &db,
        &ws,
        &conns,
        &sources,
        &a.host_query_id,
        a.join_step_index,
        Some(state.join_progress()),
        a.force.unwrap_or(false),
    )?)
}

pub fn clear_join_prepare(state: &HostState, _args: EmptyArgs) -> R<bool> {
    let db = state.db()?;
    run_clear_join_prepare(&db)?;
    Ok(true)
}

pub fn preview_prepared_join_side(state: &HostState, a: PrepSideArgs) -> R<PreviewResult> {
    let db = state.db()?;
    let cols = a.key_columns.unwrap_or_default();
    let tuples = a.key_tuples.unwrap_or_default();
    let limit = a
        .limit
        .unwrap_or_else(|| std::cmp::max(50u64, tuples.len() as u64));
    Ok(run_preview_prepared_join_side_filtered(&db, &a.side, limit, &cols, &tuples)
        .map_err(RpcError::from_preview_engine)?)
}

pub fn join_key_page(state: &HostState, a: JoinKeyPageArgs) -> R<JoinKeyPage> {
    let db = state.db()?;
    let conns = a.connections.clone().unwrap_or_default();
    let sources = a.sources.clone().unwrap_or_default();
    let (ws, sources) = lower_join!(a, &a.host_query_id, &sources, &conns)?;
    Ok(run_join_key_page(&db, &ws, &conns, &sources, &a.host_query_id,
        a.join_step_index, &a.side, a.unmatched_only, &a.search, a.offset, a.limit)?)
}

pub fn join_diagnostics(state: &HostState, a: JoinDiagArgs) -> R<JoinDiagnostics> {
    let db = state.db()?;
    let conns = a.connections.clone().unwrap_or_default();
    let sources = a.sources.clone().unwrap_or_default();
    let (ws, sources) = lower_join!(a, &a.host_query_id, &sources, &conns)?;
    // Upgrade live sides → TEMP (with progress) before anti-join scans.
    run_ensure_join_sides(
        &db,
        &ws,
        &conns,
        &sources,
        &a.host_query_id,
        a.join_step_index,
        Some(state.join_progress()),
    )?;
    set_prepare_progress(
        state.join_progress(),
        JoinPrepareProgress {
            active: true,
            fraction: 0.55,
            stage: "diagnostics".into(),
            message: "Computing unmatched / fanout counts…".into(),
            left_expensive: None,
            right_expensive: None,
        },
    );
    let out = run_join_diagnostics(&db, &ws, &conns, &sources, &a.host_query_id, a.join_step_index)?;
    set_prepare_progress(
        state.join_progress(),
        JoinPrepareProgress {
            active: false,
            fraction: 1.0,
            stage: "done".into(),
            message: "Diagnostics ready".into(),
            left_expensive: None,
            right_expensive: None,
        },
    );
    Ok(out)
}

pub fn explain_join_rows(state: &HostState, a: ExplainArgs) -> R<ExplainJoinRowsResult> {
    let db = state.db()?;
    let conns = a.connections.clone().unwrap_or_default();
    let sources = a.sources.clone().unwrap_or_default();
    let (ws, sources) = lower_join!(a, &a.host_query_id, &sources, &conns)?;
    let keys = a.keys.clone().unwrap_or_default();
    Ok(run_explain_join_rows(
        &db,
        &ws,
        &conns,
        &sources,
        &a.host_query_id,
        a.join_step_index,
        &keys,
        a.preview_offsets.as_deref(),
    )?)
}

pub fn explain_join_key(state: &HostState, a: ExplainKeyArgs) -> R<ExplainJoinKeyResult> {
    let db = state.db()?;
    let conns = a.connections.clone().unwrap_or_default();
    let sources = a.sources.clone().unwrap_or_default();
    let (ws, sources) = lower_join!(a, &a.host_query_id, &sources, &conns)?;
    let side = api::parse_join_side(&a.side)?;
    Ok(run_explain_join_key(
        &db,
        &ws,
        &conns,
        &sources,
        &a.host_query_id,
        a.join_step_index,
        side,
        &a.key_values,
    )?)
}

pub fn blame_unmatched_key(state: &HostState, a: BlameKeyArgs) -> R<BlameUnmatchedKeyResult> {
    let db = state.db()?;
    let conns = a.connections.clone().unwrap_or_default();
    let sources = a.sources.clone().unwrap_or_default();
    let (ws, sources) = lower_join!(a, &a.host_query_id, &sources, &conns)?;
    let side = api::parse_join_side(&a.side)?;
    Ok(run_blame_unmatched_key(
        &db,
        &ws,
        &conns,
        &sources,
        &a.host_query_id,
        a.join_step_index,
        side,
        &a.key_values,
    )?)
}

pub fn join_key_near_miss(state: &HostState, a: JoinDiagArgs) -> R<JoinKeyNearMiss> {
    let db = state.db()?;
    let conns = a.connections.clone().unwrap_or_default();
    let sources = a.sources.clone().unwrap_or_default();
    let (ws, sources) = lower_join!(a, &a.host_query_id, &sources, &conns)?;
    Ok(run_join_key_near_miss(&db, &ws, &conns, &sources, &a.host_query_id, a.join_step_index)?)
}

/// Read-only live tuple evidence → decisions re-bound to Host-cached evidence.
fn verify_join_tuple_evidence(
    out: &JoinKeyFuzzySuggest,
    expected: &JoinTupleReport,
    v: JoinTupleVerification,
) -> R<MatchingJoinTuplesVerified> {
    let report = out
        .tuple_report
        .as_ref()
        .ok_or_else(|| RpcError::validation("Missing live tuple report"))?;
    if v.session_id.is_empty()
        || !v.run_id.starts_with(&format!("{}:", v.session_id))
        || v.semantic_revision == 0
        || v.semantic_revision != v.expected_semantic_revision
        || v.evidence_revision == 0
        || v.decisions.is_empty()
        || report != expected
    {
        return Err(RpcError::conflict(
            "Stale or changed live tuple evidence; refresh and review again",
        ));
    }
    let mut seen = std::collections::HashSet::new();
    let mut materialized = Vec::new();
    for d in v.decisions {
        let source = report.sources.iter().find(|g| g.source.parts == d.source_parts);
        let target = report.right_universe.iter().find(|r| r.parts == d.output_values);
        let id: Value = serde_json::from_str(&d.candidate_id)
            .map_err(|_| RpcError::validation("Unknown candidate identity"))?;
        if source.is_none()
            || target.is_none()
            || id != serde_json::json!([v.run_id, d.output_values])
            || d.run_id != v.run_id
            || d.evidence_revision != v.evidence_revision
            || !seen.insert(d.source_parts.clone())
            || d.source_parts.iter().any(Option::is_none)
            || d.output_values.iter().any(Option::is_none)
            || d.source_parts
                .iter()
                .chain(d.output_values.iter())
                .any(|p| p.as_ref().map_or(true, |s| s.trim().is_empty()))
        {
            return Err(RpcError::validation(
                "Unknown, mutated, wrong-run or unsafe live tuple decision",
            ));
        }
        materialized.push(MatchingJoinTupleMaterialized {
            source_parts: source.unwrap().source.parts.clone(),
            output_values: target.unwrap().parts.clone(),
            candidate_id: d.candidate_id,
        });
    }
    Ok(MatchingJoinTuplesVerified {
        session_id: v.session_id,
        run_id: v.run_id,
        evidence_revision: v.evidence_revision,
        materialized,
    })
}

enum TupleOut {
    Suggest(JoinKeyFuzzySuggestResult),
    Verified(MatchingJoinTuplesVerified),
}

/// Shared body of `join_key_fuzzy_suggest` / `matching_verify_join_tuples`.
fn join_tuple_pipeline(state: &HostState, a: JoinDiagArgs, verify: bool) -> R<TupleOut> {
    let db = state.db()?;
    let verification = if verify {
        if a.key_index.is_some()
            || a.composite_indices.is_some()
            || a.composite_fuzzy_slot.is_some()
            || a.tuple.as_ref().map_or(true, |t| t.source_parts.is_some())
        {
            return Err(RpcError::validation(
                "Verification requires the complete Basic tuple acquisition",
            ));
        }
        Some(
            a.verification
                .clone()
                .ok_or_else(|| RpcError::validation("Missing live tuple verification"))?,
        )
    } else {
        None
    };
    let conns = a.connections.clone().unwrap_or_default();
    let sources = a.sources.clone().unwrap_or_default();
    let (ws, sources) = lower_join!(a, &a.host_query_id, &sources, &conns)?;
    let project_key = crate::matching_run_cache::MatchingRunCache::project_key(
        a.project_uid.as_deref(),
        a.project_file.as_deref(),
    );
    let session_id = a
        .matching_session_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let minted = if verification.is_none() {
        session_id
            .map(|sid| state.matching_cache().map(|mut cache| cache.begin_acquire(&project_key, sid)))
            .transpose()?
    } else {
        None
    };
    let out: JoinKeyFuzzySuggest = run_join_key_fuzzy_suggest_with_tuple(
        &db,
        &ws,
        &conns,
        &sources,
        &a.host_query_id,
        a.join_step_index,
        a.key_index,
        a.composite_indices.clone(),
        a.composite_fuzzy_slot,
        a.tuple.clone(),
    )?;
    if let Some(v) = verification {
        let mut cache = state.matching_cache()?;
        let expected = cache
            .get_basic(&project_key, &v.session_id, &v.run_id, v.evidence_revision)
            .map_err(|e| RpcError::from(e.into_host_error()))?;
        return Ok(TupleOut::Verified(verify_join_tuple_evidence(&out, &expected, v)?));
    }
    // Host-mint Basic run identity and cache the authoritative report.
    let mut result = JoinKeyFuzzySuggestResult {
        suggest: out.clone(),
        matching_session_id: None,
        run_id: None,
        evidence_revision: None,
    };
    if let (Some(sid), Some(minted), Some(report)) = (session_id, minted, out.tuple_report.clone()) {
        let mut cache = state.matching_cache()?;
        cache
            .try_install_basic(&project_key, sid, &minted, report)
            .map_err(|e| RpcError::from(e.into_host_error()))?;
        result.matching_session_id = Some(sid.to_string());
        result.run_id = Some(minted.run_id.clone());
        result.evidence_revision = Some(minted.evidence_revision);
    }
    Ok(TupleOut::Suggest(result))
}

pub fn join_key_fuzzy_suggest(state: &HostState, a: JoinDiagArgs) -> R<JoinKeyFuzzySuggestResult> {
    match join_tuple_pipeline(state, a, false)? {
        TupleOut::Suggest(r) => Ok(r),
        TupleOut::Verified(_) => Err(HostError::internal("unexpected verify result", "join_tuple").into()),
    }
}

pub fn matching_verify_join_tuples(state: &HostState, a: JoinDiagArgs) -> R<MatchingJoinTuplesVerified> {
    match join_tuple_pipeline(state, a, true)? {
        TupleOut::Verified(r) => Ok(r),
        TupleOut::Suggest(_) => Err(HostError::internal("unexpected suggest result", "join_tuple").into()),
    }
}

pub fn key_map_fuzzy_suggest(state: &HostState, a: KeyMapFuzzyArgs) -> R<dwh_engine::KeyMapFuzzySuggest> {
    let db = state.db()?;
    Ok(dwh_engine::key_map_fuzzy_suggest(
        &db,
        &a.workspace,
        &a.connections,
        &a.left,
        &a.right,
        a.options,
    )?)
}

// ---------------------------------------------------------------------------
// Heavy: Matching Advanced Join (acquire / lookup / verify)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum JoinMode {
    Acquire,
    Lookup,
    Verify,
}

enum JoinOut {
    Snapshot(MatchingJoinSnapshot),
    Lookup(MatchingJoinLookupResult),
    Verified(MatchingJoinVerified),
}

fn join_pipeline(state: &HostState, mode: JoinMode, mut a: MatchingAcquireJoinArgs) -> R<JoinOut> {
    let db = state.db()?;
    let verification = a.verification.take();
    let lookup = a.lookup.take();
    if (mode == JoinMode::Lookup) != lookup.is_some() {
        return Err(HostError::validation(
            "Lookup is required only for matching_lookup_join_candidates",
        )
        .into());
    }
    if (mode == JoinMode::Verify) != verification.is_some() {
        return Err(HostError::validation(
            "Verification is required only for matching_verify_join_candidates",
        )
        .into());
    }
    let project_key = crate::matching_run_cache::MatchingRunCache::project_key(
        a.project_uid.as_deref(),
        a.project_file.as_deref(),
    );
    let minted = if mode == JoinMode::Acquire {
        Some(state.matching_cache()?.begin_acquire(&project_key, &a.session_id))
    } else {
        None
    };
    let (run_id, evidence_revision) = if let Some(ref m) = minted {
        (m.run_id.clone(), m.evidence_revision)
    } else if let Some(ref v) = verification {
        (v.run_id.clone(), v.evidence_revision)
    } else if let Some(ref l) = lookup {
        (l.run_id.clone(), l.evidence_revision)
    } else {
        return Err(HostError::validation("Host-minted run identity required").into());
    };
    // Stamp args so reacquire uses the same Host identity for freshness compare.
    a.run_id = Some(run_id.clone());
    a.evidence_revision = Some(evidence_revision);
    let (ws, sources) = api::lower_focused(
        &a.workspace,
        &a.query_id,
        &a.sources,
        &a.connections,
        a.project_file.as_deref(),
        a.project_uid.as_deref(),
        &a.references,
        &a.connection_bindings,
        a.execution_engine,
    )?;
    let fresh = commands::matching::matching_acquire_join(
        &db,
        &a,
        &ws,
        &sources,
        &run_id,
        evidence_revision,
    )?;
    if let Some(m) = minted {
        let mut cache = state.matching_cache()?;
        // Late/cancelled/oversized acquires must surface failure (no silent drop).
        cache
            .try_install(&project_key, m.install_generation, fresh.clone())
            .map_err(|e| RpcError::from(e.into_host_error()))?;
    }
    let resolve_cached = |session_id: &str,
                          run_id: &str,
                          evidence_revision: u64,
                          semantic: Option<u64>|
     -> R<MatchingJoinSnapshot> {
        let mut cache = state.matching_cache()?;
        cache
            .get(&project_key, session_id, run_id, evidence_revision, semantic)
            .map_err(|e| RpcError::from(e.into_host_error()))
    };
    if let Some(l) = lookup {
        let expected = resolve_cached(
            &a.session_id,
            &l.run_id,
            l.evidence_revision,
            Some(a.plan.semantic_revision),
        )?;
        // Freshness reacquire must share Host identity with cached evidence.
        let fresh = MatchingJoinSnapshot {
            run_id: expected.run_id.clone(),
            evidence_revision: expected.evidence_revision,
            ..fresh
        };
        Ok(JoinOut::Lookup(commands::matching::matching_lookup_join_candidates(fresh, &expected, l)?))
    } else if let Some(v) = verification {
        let expected = resolve_cached(
            &a.session_id,
            &v.run_id,
            v.evidence_revision,
            Some(v.expected_semantic_revision),
        )?;
        let fresh = MatchingJoinSnapshot {
            run_id: expected.run_id.clone(),
            evidence_revision: expected.evidence_revision,
            ..fresh
        };
        Ok(JoinOut::Verified(commands::matching::matching_verify_join_candidates(fresh, &expected, v)?))
    } else {
        Ok(JoinOut::Snapshot(fresh))
    }
}

fn join_out_mismatch() -> RpcError {
    HostError::internal("unexpected Advanced Join result variant", "join_pipeline").into()
}

pub fn matching_acquire_join(state: &HostState, a: MatchingAcquireJoinArgs) -> R<MatchingJoinSnapshot> {
    match join_pipeline(state, JoinMode::Acquire, a)? {
        JoinOut::Snapshot(s) => Ok(s),
        _ => Err(join_out_mismatch()),
    }
}

pub fn matching_lookup_join_candidates(
    state: &HostState,
    a: MatchingAcquireJoinArgs,
) -> R<MatchingJoinLookupResult> {
    match join_pipeline(state, JoinMode::Lookup, a)? {
        JoinOut::Lookup(s) => Ok(s),
        _ => Err(join_out_mismatch()),
    }
}

pub fn matching_verify_join_candidates(
    state: &HostState,
    a: MatchingAcquireJoinArgs,
) -> R<MatchingJoinVerified> {
    match join_pipeline(state, JoinMode::Verify, a)? {
        JoinOut::Verified(s) => Ok(s),
        _ => Err(join_out_mismatch()),
    }
}

// ---------------------------------------------------------------------------
// Heavy: Dataset Matching
// ---------------------------------------------------------------------------

/// Preview lowering visits only the focused query, so independent RIGHT queries (especially
/// external project references) would be missing. Resolve both selected roots first.
fn lower_dataset(a: &MatchingDatasetArgs) -> R<(Workspace, Vec<dwh_pipeline::SourceDef>)> {
    let mut both_ws = a.workspace.clone();
    both_ws.focus_query_id = a.request.plan.source_ref.clone();
    let lowered = api::lower_for_operation(
        &both_ws,
        &a.sources,
        &a.connections,
        a.project_file.as_deref(),
        a.project_uid.as_deref(),
        &a.references,
        &a.connection_bindings,
        a.execution_engine,
        ResolveKind::Export {
            published_ids: vec![a.request.plan.source_ref.clone(), a.request.plan.target_ref.clone()],
        },
        Vec::new(),
    )?;
    Ok((lowered.workspace, lowered.sources))
}

pub fn matching_semantic_prepare(state:&HostState,a:commands::matching::SemanticHostPrepareArgs)->R<dwh_engine::SemanticRunReceipt>{
    let (ws,sources)=lower_dataset(&a.dataset)?;
    let db=state.db()?;
    Ok(dwh_engine::semantic_prepare_run(&db,&ws,&a.dataset.connections,&sources,
        &a.dataset.request.plan,a.semantic)?)
}
pub fn matching_semantic_candidates(state:&HostState,a:dwh_engine::SemanticCandidatesRequest)->R<dwh_engine::SemanticCandidatePage>{
    Ok(dwh_engine::semantic_candidates(&*state.db()?,a)?)
}
pub fn matching_semantic_verify(state:&HostState,a:dwh_engine::SemanticVerifyRequest)->R<dwh_engine::SemanticVerification>{
    Ok(dwh_engine::semantic_verify(&*state.db()?,a)?)
}
pub fn matching_semantic_decide(state:&HostState,a:dwh_engine::SemanticDecisionRequest)->R<bool>{
    Ok(dwh_engine::semantic_decide(&*state.db()?,a)?)
}
pub fn matching_semantic_left_page(state:&HostState,a:dwh_engine::SemanticLeftPageRequest)->R<dwh_engine::SemanticLeftPage>{
    Ok(dwh_engine::semantic_left_page(&*state.db()?,a)?)
}
pub fn matching_semantic_approved(state:&HostState,a:dwh_engine::SemanticRunArgs)->R<Vec<dwh_engine::SemanticApprovedRow>>{
    Ok(dwh_engine::semantic_approved(&*state.db()?,a)?)
}
pub fn matching_semantic_finalize(state:&HostState,a:dwh_engine::SemanticRunArgs)->R<DatasetMatchingRun>{
    Ok(dwh_engine::semantic_finalize(&*state.db()?,a)?)
}
pub fn matching_semantic_drop(state:&HostState,a:dwh_engine::SemanticRunArgs)->R<bool>{
    let db=state.db()?;
    let result=dwh_engine::semantic_drop(&db,dwh_engine::SemanticRunArgs{
        run_id:a.run_id.clone(),evidence_revision:a.evidence_revision.clone()})?;
    if result {dwh_engine::drop_dataset_matching_run(&db,&a.run_id)?;}
    Ok(result)
}
fn semantic_checkpoint_root(a:&commands::matching::SemanticHostProgressArgs)->R<std::path::PathBuf>{
    Ok(api::matching_progress_root(&a.project_file,&a.project_uid)?)
}
pub fn matching_semantic_checkpoint(state:&HostState,a:commands::matching::SemanticHostProgressArgs)->R<String>{
    let root=semantic_checkpoint_root(&a)?;
    let _res=state.resources.lock_path(ResourceKind::MatchingProgress,&root,true)?;
    Ok(dwh_engine::semantic_checkpoint(&*state.db()?,&root,dwh_engine::SemanticCheckpointRequest{
        run_id:a.run_id,evidence_revision:a.evidence_revision,slot:a.slot,
        expected_checkpoint_revision:a.expected_checkpoint_revision,
    })?)
}
pub fn matching_semantic_restore(state:&HostState,a:commands::matching::SemanticHostProgressArgs)->R<dwh_engine::SemanticRunReceipt>{
    let root=semantic_checkpoint_root(&a)?;
    let _res=state.resources.lock_path(ResourceKind::MatchingProgress,&root,true)?;
    Ok(dwh_engine::semantic_restore(&*state.db()?,&root,dwh_engine::SemanticCheckpointRequest{
        run_id:a.run_id,evidence_revision:a.evidence_revision,slot:a.slot,
        expected_checkpoint_revision:a.expected_checkpoint_revision,
    })?)
}
pub fn matching_semantic_discard_checkpoint(state:&HostState,a:commands::matching::SemanticHostProgressArgs)->R<bool>{
    let root=semantic_checkpoint_root(&a)?;
    let _res=state.resources.lock_path(ResourceKind::MatchingProgress,&root,true)?;
    let expected=a.expected_checkpoint_revision.as_deref().ok_or_else(||RpcError::validation("checkpoint revision required"))?;
    Ok(dwh_engine::semantic_discard_checkpoint(&root,&a.slot,expected)?)
}
pub fn matching_semantic_list_checkpoints(_state:&HostState,a:commands::matching::MatchingProgressListArgs)->R<Vec<dwh_engine::SemanticCheckpointSummary>>{
    let root=api::matching_progress_root(&a.project_file,&a.project_uid)?;
    Ok(dwh_engine::semantic_list_checkpoints(&root)?)
}

pub fn matching_dataset_estimate(state: &HostState, a: MatchingDatasetArgs) -> R<DatasetMatchingEstimate> {
    let db = state.db()?;
    let (ws, sources) = lower_dataset(&a)?;
    Ok(estimate_dataset_matching(&db, &ws, &a.connections, &sources, &a.request)?)
}

pub fn matching_dataset_evaluate(state: &HostState, a: MatchingDatasetArgs) -> R<DatasetMatchingRun> {
    let db = state.db()?;
    let (ws, sources) = lower_dataset(&a)?;
    Ok(evaluate_dataset_matching(&db, &ws, &a.connections, &sources, &a.request)?)
}

pub fn matching_dataset_start(state: &HostState, a: MatchingDatasetArgs) -> R<DatasetMatchingProgress> {
    let db = state.db()?;
    let (ws, sources) = lower_dataset(&a)?;
    Ok(start_progressive_dataset_matching(&db, &ws, &a.connections, &sources, &a.request)?)
}

pub fn matching_dataset_advance(state: &HostState, a: MatchingDatasetPageArgs) -> R<DatasetMatchingProgress> {
    let db = state.db()?;
    Ok(advance_progressive_dataset_matching(&db, &a.run_id)?)
}

pub fn matching_dataset_page(state: &HostState, a: MatchingDatasetPageArgs) -> R<DatasetMatchingPage> {
    let db = state.db()?;
    Ok(dataset_matching_page(&db, &a.run_id, a.page, a.page_size, a.filter.as_deref())?)
}

pub fn matching_dataset_candidates(
    state: &HostState,
    a: MatchingDatasetPageArgs,
) -> R<DatasetMatchingPage> {
    let db = state.db()?;
    Ok(dataset_matching_candidates(
        &db,
        &a.run_id,
        a.left_id.ok_or_else(|| RpcError::validation("leftId required"))?,
        a.page,
        a.page_size,
    )?)
}

pub fn matching_dataset_drop(state: &HostState, a: MatchingDatasetPageArgs) -> R<MatchingDatasetReleased> {
    let db = state.db()?;
    drop_dataset_matching_run(&db, &a.run_id)?;
    Ok(MatchingDatasetReleased { released: true })
}

pub fn matching_dataset_compare(
    state: &HostState,
    a: MatchingDatasetPageArgs,
) -> R<DatasetMatchingComparison> {
    let db = state.db()?;
    Ok(compare_dataset_matching(
        &db,
        &a.run_id,
        &a.other_run_id.ok_or_else(|| RpcError::validation("otherRunId required"))?,
    )?)
}

pub fn matching_dataset_decide(state: &HostState, a: DatasetReviewRequest) -> R<DatasetReviewStats> {
    let db = state.db()?;
    Ok(dataset_matching_decide(&db, &a)?)
}

pub fn matching_dataset_confirm_clear(
    state: &HostState,
    a: MatchingDatasetPageArgs,
) -> R<DatasetReviewStats> {
    let db = state.db()?;
    Ok(dataset_matching_confirm_unambiguous(&db, &a.run_id)?)
}

pub fn matching_dataset_review_stats(
    state: &HostState,
    a: MatchingDatasetPageArgs,
) -> R<DatasetReviewStats> {
    let db = state.db()?;
    Ok(dataset_matching_review_stats(&db, &a.run_id)?)
}

pub fn matching_dataset_approved_page(
    state: &HostState,
    a: MatchingDatasetPageArgs,
) -> R<DatasetApprovedMappingPage> {
    let db = state.db()?;
    Ok(dataset_matching_approved_page(&db, &a.run_id, a.page, a.page_size)?)
}

pub fn matching_dataset_publication_history(
    state: &HostState,
    a: MatchingDatasetPageArgs,
) -> R<Vec<MatchingPublicationHistoryRow>> {
    let db = state.db()?;
    Ok(matching_publication_history(&db, &a.run_id)?)
}

pub fn matching_dataset_publish_source(
    state: &HostState,
    a: MatchingPublishSourceArgs,
) -> R<MatchingPublicationReceipt> {
    let db = state.db()?;
    let map = a
        .workspace
        .key_maps
        .iter()
        .find(|m| m.id == a.key_map_id)
        .ok_or_else(|| RpcError::not_found("Source Mapping no longer exists in the project workspace"))?;
    if let Some(reason) = source_write_refusal(a.import_registry.as_ref(), map) {
        return Err(HostError::validation(reason).into());
    }
    Ok(publish_confirmed_source(
        &db,
        &a.run_id,
        map,
        &a.connection_string,
        a.max_batches.unwrap_or(25),
    )?)
}

pub fn matching_progress_save(state: &HostState, a: MatchingProgressArgs) -> R<MatchingCheckpoint> {
    let root = api::matching_progress_root(&a.project_file, &a.project_uid)?;
    let _res = state
        .resources
        .lock_path(ResourceKind::MatchingProgress, &root, true)?;
    let db = state.db()?;
    let run = a.run.ok_or_else(|| RpcError::validation("Matching Save Progress requires run"))?;
    let plan = a
        .plan
        .ok_or_else(|| RpcError::validation("Matching Save Progress requires plan and input fingerprint"))?;
    Ok(checkpoint_dataset_matching(
        &db,
        &root,
        &a.slot,
        a.label.as_deref().unwrap_or(&a.slot),
        plan,
        &run,
        a.finished,
        a.expected_revision.as_deref(),
    )?)
}

pub fn matching_progress_pause(state: &HostState, a: MatchingProgressArgs) -> R<String> {
    let root = api::matching_progress_root(&a.project_file, &a.project_uid)?;
    let _res = state.resources.lock_path(ResourceKind::MatchingProgress, &root, true)?;
    let db = state.db()?;
    let run_id = a.run_id.ok_or_else(|| RpcError::validation("pause requires runId"))?;
    let plan = a.plan.ok_or_else(|| RpcError::validation("pause requires matching plan"))?;
    Ok(checkpoint_paused_dataset_matching(&db, &root, &a.slot, &run_id, plan,
        a.expected_revision.as_deref())?)
}

pub fn matching_progress_discard(state: &HostState, a: MatchingProgressArgs) -> R<bool> {
    let root = api::matching_progress_root(&a.project_file, &a.project_uid)?;
    let _res = state.resources.lock_path(ResourceKind::MatchingProgress, &root, true)?;
    let revision = a.expected_revision.ok_or_else(|| RpcError::validation("Discard requires expectedRevision"))?;
    Ok(discard_paused_dataset_matching(&root, &a.slot, &revision)?)
}

pub fn matching_progress_resume_paused(state: &HostState, a: MatchingProgressArgs) -> R<MatchingPausedRestore> {
    let root = api::matching_progress_root(&a.project_file, &a.project_uid)?;
    let db = state.db()?;
    Ok(restore_paused_dataset_matching(&db, &root, &a.slot)?)
}

pub fn matching_progress_restore(state: &HostState, a: MatchingProgressArgs) -> R<MatchingCheckpoint> {
    let db = state.db()?;
    let root = api::matching_progress_root(&a.project_file, &a.project_uid)?;
    Ok(restore_dataset_matching(&db, &root, &a.slot)?)
}

pub fn matching_progress_list(
    state: &HostState,
    a: MatchingProgressListArgs,
) -> R<Vec<MatchingProgressSummary>> {
    let _db = state.db()?;
    let root = api::matching_progress_root(&a.project_file, &a.project_uid)?;
    Ok(list_matching_progress(&root)?)
}

// ---------------------------------------------------------------------------
// KeyMap warehouse R/W + export seed sync
// ---------------------------------------------------------------------------

pub fn write_key_map(state: &HostState, a: commands::keymap::KeyMapWhArgs) -> R<KeyMapWriteResult> {
    let db = state.db()?;
    commands::keymap::write_key_map(&db, a)
}

pub fn read_key_map(state: &HostState, a: commands::keymap::KeyMapWhArgs) -> R<KeyMapReadResult> {
    let db = state.db()?;
    commands::keymap::read_key_map(&db, a)
}

pub fn sync_key_maps_from_export_cmd(state: &HostState, a: SyncKeyMapsArgs) -> R<SyncKeyMapsOut> {
    let export_dir = PathBuf::from(&a.export_path);
    let _res = state
        .resources
        .lock_path(ResourceKind::ExportDir, &export_dir, true)?;
    let mut ws = a.workspace;
    let result: KeyMapSyncResult = sync_key_maps_from_export(&mut ws, Path::new(&a.export_path))?;
    Ok(SyncKeyMapsOut { workspace: ws, result })
}

pub fn push_key_map_to_export_cmd(state: &HostState, a: PushKeyMapArgs) -> R<KeyMapSeedPushResult> {
    let export_dir = PathBuf::from(&a.export_path);
    let _res = state
        .resources
        .lock_path(ResourceKind::ExportDir, &export_dir, true)?;
    let path = push_key_map_to_export(Path::new(&a.export_path), &a.key_map)?;
    Ok(KeyMapSeedPushResult { path })
}

pub fn remove_key_map_from_export_cmd(
    state: &HostState,
    a: RemoveKeyMapSeedArgs,
) -> R<KeyMapSeedRemoveResult> {
    let export_dir = PathBuf::from(&a.export_path);
    let _res = state
        .resources
        .lock_path(ResourceKind::ExportDir, &export_dir, true)?;
    let path = remove_key_map_from_export(Path::new(&a.export_path), &a.map_id)?;
    Ok(KeyMapSeedRemoveResult { path })
}

// ---------------------------------------------------------------------------
// Export / dbt
// ---------------------------------------------------------------------------

pub fn preview_dbt_model(state: &HostState, a: PreviewDbtArgs) -> R<PreviewDbtModel> {
    let db = state.db()?;
    let dialect = a.target_dialect.unwrap_or_default();
    let conns = a.connections.clone().unwrap_or_default();
    let sources = a.sources.clone().unwrap_or_default();
    let (ws, sources) = api::lower_focused(
        &a.workspace,
        &a.query_id,
        &sources,
        &conns,
        a.project_file.as_deref(),
        a.project_uid.as_deref(),
        &a.references,
        &a.connection_bindings,
        a.execution_engine.or(a.target_dialect),
    )?;
    let prepared = run_prepare_workspace(&db, &ws, &conns, &sources)?;
    for w in &prepared.warnings {
        eprintln!("[dwh] prepare warning: {w}");
    }
    Ok(preview_dbt_model_sql_with_seeds_and_sources(
        &ws,
        &a.query_id,
        dialect,
        &prepared.seeds,
        &sources,
        &prepared.sql_models,
    )?)
}

pub fn export_dbt(state: &HostState, a: ExportArgs) -> R<ExportResult> {
    let export_dir = PathBuf::from(&a.output_dir);
    let _res = state
        .resources
        .lock_path(ResourceKind::ExportDir, &export_dir, true)?;
    let db = state.db()?;
    let target = a.dbt_target.unwrap_or(DbtTarget::V1);
    let dialect = a.target_dialect.unwrap_or_default();
    let conns = a.connections.clone().unwrap_or_default();
    let sources = a.sources.clone().unwrap_or_default();
    let published = a.outputs.clone().unwrap_or_default();
    let lowered = api::lower_for_operation(
        &a.workspace,
        &sources,
        &conns,
        a.project_file.as_deref(),
        a.project_uid.as_deref(),
        &a.references,
        &a.connection_bindings,
        a.execution_engine,
        ResolveKind::Export {
            published_ids: published.clone(),
        },
        published,
    )?;
    let prepared = run_prepare_workspace(&db, &lowered.workspace, &conns, &lowered.sources)?;
    for w in &prepared.warnings {
        eprintln!("[dwh] prepare warning: {w}");
    }
    let seeds = &prepared.seeds;
    let sql_models = &prepared.sql_models;
    let pg_schema = a
        .destination_schema
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("public");
    let path = match (a.execution_engine, a.destination_kind) {
        (Some(eng), Some(dest)) => {
            use dwh_pipeline::DestinationKind;
            let engine = ExecutionEngine::from_dialect(eng);
            let destination = match dest {
                WarehouseDialect::Duckdb => DestinationKind::Duckdb,
                WarehouseDialect::Postgres => DestinationKind::Postgres,
            };
            DbtProducer.produce_routed_with_schema_and_sources(
                &a.pipeline_name,
                &lowered.workspace,
                &a.output_dir,
                target,
                engine,
                destination,
                pg_schema,
                &lowered.published_query_ids,
                seeds,
                &lowered.sources,
                sql_models,
                lowered.provenance_json.as_deref(),
            )?
        }
        _ => {
            if let Some(body) = lowered.provenance_json.as_deref() {
                use dwh_pipeline::DestinationKind;
                let has_files = lowered.workspace.queries.iter().any(|q| {
                    q.steps.iter().any(|s| {
                        matches!(
                            s,
                            TransformationStep::LoadCsv { .. } | TransformationStep::LoadParquet { .. }
                        )
                    })
                });
                let (engine, destination) = match (dialect, has_files) {
                    (WarehouseDialect::Postgres, true) => {
                        (ExecutionEngine::Duckdb, DestinationKind::Postgres)
                    }
                    (WarehouseDialect::Postgres, false) => {
                        (ExecutionEngine::Postgres, DestinationKind::Postgres)
                    }
                    (WarehouseDialect::Duckdb, _) => (ExecutionEngine::Duckdb, DestinationKind::Duckdb),
                };
                let schema = match engine {
                    ExecutionEngine::Postgres => "sys",
                    ExecutionEngine::Duckdb => "public",
                };
                DbtProducer.produce_routed_with_schema_and_sources(
                    &a.pipeline_name,
                    &lowered.workspace,
                    &a.output_dir,
                    target,
                    engine,
                    destination,
                    schema,
                    &lowered.published_query_ids,
                    seeds,
                    &[],
                    sql_models,
                    Some(body),
                )?
            } else {
                DbtProducer.produce_with_seeds(
                    &a.pipeline_name,
                    &lowered.workspace,
                    &a.output_dir,
                    target,
                    dialect,
                    seeds,
                    sql_models,
                )?
            }
        }
    };
    let files = walk_export_tree(&path)?;
    let mut result = ExportResult::with_files(path.clone(), files);
    if a.skip_parse.unwrap_or(false) {
        result.dbt_parse_ok = true;
        result.dbt_parse_log = String::new();
    } else {
        let candidates = api::dbt_bin_candidates();
        let bin = resolve_dbt_bin(&candidates);
        let env = dbt_env_from_connections(&conns, a.destination_connection_id.as_deref());
        let outcome = dbt_parse_with_env(&path, bin.as_deref(), &env);
        result.dbt_parse_ok = outcome.ok;
        result.dbt_parse_log = outcome.log;
    }
    Ok(result)
}

fn resolve_dbt_cli_env(a: &PathArg) -> HashMap<String, String> {
    if let Some(env) = &a.env {
        if !env.is_empty() {
            return env.clone();
        }
    }
    dbt_env_from_connections(
        a.connections.as_deref().unwrap_or(&[]),
        a.destination_connection_id.as_deref(),
    )
}

pub fn parse_export(state: &HostState, a: PathArg) -> R<DbtCommandOutcome> {
    let export_dir = PathBuf::from(&a.path);
    let _res = state
        .resources
        .lock_path(ResourceKind::ExportDir, &export_dir, true)?;
    let candidates = api::dbt_bin_candidates();
    let bin = resolve_dbt_bin(&candidates);
    let env = resolve_dbt_cli_env(&a);
    let outcome = dbt_parse_with_env(&a.path, bin.as_deref(), &env);
    Ok(DbtCommandOutcome { ok: outcome.ok, log: outcome.log })
}

pub fn build_export(state: &HostState, a: PathArg) -> R<DbtCommandOutcome> {
    let export_dir = PathBuf::from(&a.path);
    let _res = state
        .resources
        .lock_path(ResourceKind::ExportDir, &export_dir, true)?;
    let candidates = api::dbt_bin_candidates();
    let bin = resolve_dbt_bin(&candidates);
    let env = resolve_dbt_cli_env(&a);
    let outcome = dbt_build_with_env(&a.path, bin.as_deref(), &env);
    Ok(DbtCommandOutcome { ok: outcome.ok, log: outcome.log })
}

pub fn list_export_tree(_state: &HostState, a: PathArg) -> R<Vec<String>> {
    Ok(walk_export_tree(&a.path)?)
}

// ---------------------------------------------------------------------------
// Postgres / import
// ---------------------------------------------------------------------------

pub fn list_postgres_objects(state: &HostState, a: ConnStrArgs) -> R<Vec<PostgresObject>> {
    if a.connection_string.trim().is_empty() {
        return Err(dwh_pipeline::DomainError::validation("Connection string is empty").into());
    }
    let db = state.db()?;
    run_list_postgres_objects(&db, &a.connection_string)
        .map_err(|e| dwh_pipeline::DomainError::validation(e).into())
}

pub fn pg_import_fingerprint(
    _state: &HostState,
    a: commands::pg_import::PgImportFingerprintArgs,
) -> R<commands::pg_import::PgImportFingerprintResult> {
    commands::pg_import::pg_import_fingerprint(a)
}

pub fn scan_postgres_import(
    state: &HostState,
    a: commands::pg_import::PgImportScanArgs,
) -> R<Vec<commands::pg_import::PgImportScanHit>> {
    let db = state.db()?;
    commands::pg_import::scan_pg_import(&db, a)
}

pub fn diagnose_postgres_mapping(
    state: &HostState,
    a: commands::pg_import::PgImportDiagnoseArgs,
) -> R<MappingKeyDiagnosis> {
    let db = state.db()?;
    commands::pg_import::diagnose_pg_import(&db, a)
}

pub fn commit_pg_import(
    state: &HostState,
    a: commands::pg_import::PgImportCommitArgs,
) -> R<PgImportOutcome> {
    let db = state.db()?;
    commands::pg_import::commit_pg_import_cmd(&db, a)
}

pub fn describe_postgres_object(state: &HostState, a: DescribeArgs) -> R<Vec<PostgresColumn>> {
    let db = state.db()?;
    Ok(run_describe_postgres_object(&db, &a.connection_string, &a.schema, &a.table_name)?)
}

pub fn test_postgres_connection(state: &HostState, a: ConnStrArgs) -> R<()> {
    if a.connection_string.trim().is_empty() {
        return Err(dwh_pipeline::DomainError::validation("Connection string is empty").into());
    }
    let db = state.db()?;
    run_test_postgres_connection(&db, &a.connection_string)
        .map_err(|e| dwh_pipeline::DomainError::validation(e))?;
    Ok(())
}

// ---------------------------------------------------------------------------
// References (ADR-0025)
// ---------------------------------------------------------------------------

pub fn reference_statuses_cmd(_state: &HostState, a: ReferenceStatusesArgs) -> R<Vec<ReferenceStatus>> {
    Ok(reference_statuses(Path::new(&a.project_file), &a.references))
}

pub fn make_project_reference_cmd(_state: &HostState, a: MakeReferenceArgs) -> R<ProjectReference> {
    make_project_reference(
        Path::new(&a.project_file),
        Path::new(&a.owner_file),
        &a.alias,
    )
    .map_err(|e| dwh_pipeline::DomainError::validation(e).into())
}

pub fn relink_reference_cmd(_state: &HostState, a: RelinkReferenceArgs) -> R<ProjectReference> {
    relink_reference(
        Path::new(&a.project_file),
        &a.reference,
        Path::new(&a.owner_file),
    )
    .map_err(|e| dwh_pipeline::DomainError::validation(e).into())
}

pub fn refresh_reference_cmd(_state: &HostState, a: RefreshReferenceArgs) -> R<ProjectReference> {
    let available: Vec<String> = a.connections.iter().map(|c| c.id.clone()).collect();
    refresh_reference(
        &ResolveInput {
            root_file: Path::new(&a.project_file),
            project_uid: &a.project_uid,
            execution_engine: ExecutionEngine::from_dialect(
                a.execution_engine.unwrap_or(WarehouseDialect::Duckdb),
            ),
            references: &a.references,
            connection_bindings: &a.connection_bindings,
            workspace: &a.workspace,
            sources: &a.sources,
            available_connections: &available,
            kind: ResolveKind::ValidateAll,
        },
        &a.reference_id,
    )
    .map_err(|e| dwh_pipeline::DomainError::validation(e).into())
}

pub fn reference_consumers_cmd(_state: &HostState, a: ReferenceConsumersArgs) -> R<Vec<String>> {
    Ok(reference_consumers(&a.workspace, &a.reference_id))
}

pub fn copy_referenced_object_cmd(_state: &HostState, a: CopyReferencedArgs) -> R<CopiedObject> {
    let available: Vec<String> = a.connections.iter().map(|c| c.id.clone()).collect();
    copy_referenced_object(
        Path::new(&a.project_file),
        &a.references,
        &a.connection_bindings,
        &available,
        ExecutionEngine::from_dialect(a.execution_engine.unwrap_or(WarehouseDialect::Duckdb)),
        &a.reference_id,
        a.kind,
        &a.object_id,
        &a.new_local_id,
        &a.new_name,
    )
    .map_err(|e| dwh_pipeline::DomainError::validation(e).into())
}

// ---------------------------------------------------------------------------
// Project / settings / workspace bootstrap
// ---------------------------------------------------------------------------

/// Standalone tool saves must not alter the last-opened project.
pub fn save_project_tool(
    state: &HostState,
    a: commands::project::SaveProjectArgs,
) -> R<commands::project::ProjectContext> {
    let path = PathBuf::from(&a.path);
    let _res = state
        .resources
        .lock_path(ResourceKind::ProjectFile, &path, true)?;
    commands::project::save_project(a)
}

pub fn save_project(
    state: &HostState,
    a: commands::project::SaveProjectArgs,
) -> R<commands::project::ProjectContext> {
    let path = PathBuf::from(&a.path);
    let _res = state
        .resources
        .lock_path(ResourceKind::ProjectFile, &path, true)?;
    let path_str = a.path.clone();
    let ctx = commands::project::save_project(a)?;
    api::remember_project_path(&path_str)?;
    Ok(ctx)
}

pub fn load_project(
    _state: &HostState,
    a: commands::project::LoadProjectArgs,
) -> R<commands::project::ProjectContext> {
    let path = a.path.clone();
    let (ctx, remember) = commands::project::load_project(a)?;
    // Default false: reference catalogs / peeks must not steal the session path.
    if remember {
        let _ = api::remember_project_path(&path);
    }
    Ok(ctx)
}

pub fn get_last_project_path(_state: &HostState, _args: EmptyArgs) -> R<Option<String>> {
    let file = api::session_file()?;
    if !file.is_file() {
        return Ok(None);
    }
    let raw = std::fs::read_to_string(&file).map_err(|e| RpcError::internal(e.to_string(), "read_last_project_session"))?;
    let session: api::AppSession = serde_json::from_str(&raw).unwrap_or_default();
    Ok(session
        .last_project_path
        .filter(|p| PathBuf::from(p).is_file()))
}

pub fn get_app_settings(_state: &HostState, _args: EmptyArgs) -> R<AppSettings> {
    let mut s = settings_io::load_settings()?;
    // Panel-width saves round-trip this object. Never send the key out.
    s.llm.api_key.clear();
    Ok(s)
}

pub fn set_app_settings(state: &HostState, a: SetAppSettingsArgs) -> R<()> {
    let settings_path = crate::secrets_io::dwh_home_dir()
        .map_err(|e| RpcError::from(dwh_pipeline::DomainError::internal(e)))?
        .join("settings.json");
    let _res = state
        .resources
        .lock_path(ResourceKind::Settings, &settings_path, true)?;
    let mut settings = a.settings;
    // Panel-width / Options / Recent saves must not clobber llm (base URL, model, key).
    if let Ok(prev) = settings_io::load_settings() {
        settings.llm = prev.llm;
    }
    settings.normalize_for_save();
    settings_io::save_settings(&settings)
        .map_err(|e| RpcError::from(dwh_pipeline::DomainError::validation(e)))?;
    Ok(())
}

pub fn dbt_setup_status(_state: &HostState, _args: EmptyArgs) -> R<dbt_setup::DbtSetupStatus> {
    Ok(dbt_setup::setup_status(&api::dbt_bin_candidates())?)
}

pub fn dbt_install_script(_state: &HostState, _args: EmptyArgs) -> R<dbt_setup::DbtInstallScript> {
    Ok(dbt_setup::install_script()?)
}

pub fn install_dbt_venv(_state: &HostState, _args: EmptyArgs) -> R<dbt_setup::DbtInstallResult> {
    Ok(dbt_setup::install_dbt_venv()?)
}

pub fn get_global_connections(
    _state: &HostState,
    _args: EmptyArgs,
) -> R<Vec<dwh_pipeline::ConnectionDef>> {
    Ok(connections_io::load_global_connections()?)
}

pub fn set_global_connections(state: &HostState, a: GlobalConnectionsArgs) -> R<()> {
    let path = crate::secrets_io::dwh_home_dir()
        .map_err(|e| RpcError::from(dwh_pipeline::DomainError::internal(e)))?
        .join("connections.json");
    let _res = state
        .resources
        .lock_path(ResourceKind::Connections, &path, true)?;
    connections_io::save_global_connections(&a.connections)
        .map_err(|e| RpcError::from(dwh_pipeline::DomainError::validation(e)))?;
    Ok(())
}

pub fn load_demo_workspace(_state: &HostState, a: DemoArgs) -> R<Workspace> {
    Ok(api::load_demo_workspace(&a.name)?)
}

pub fn load_sample_workspace(_state: &HostState, _args: EmptyArgs) -> R<Workspace> {
    Ok(api::load_demo_workspace("sales")?)
}

pub fn list_help_labs(_state: &HostState, _args: EmptyArgs) -> R<Vec<crate::demo_help_labs::HelpLabCard>> {
    let fixtures = api::find_fixtures_dir()?;
    Ok(crate::demo_help_labs::load_help_lab_catalog(&fixtures)?)
}

// ---------------------------------------------------------------------------
// Domain authority: query_edit + Mapping (ADR-0056 Phases C/D; no DuckDB)
// ---------------------------------------------------------------------------

pub fn query_edit(
    _state: &HostState,
    a: dwh_pipeline::QueryEditArgs,
) -> R<dwh_pipeline::QueryEditResponse> {
    commands::query_edit::handle(a)
}

pub fn mapping_tuple_plan(
    _state: &HostState,
    a: commands::mapping::MappingTuplePlanArgs,
) -> R<commands::mapping::MappingTuplePlanResponse> {
    commands::mapping::tuple_plan(a)
}

pub fn mapping_apply_plan(
    _state: &HostState,
    a: commands::mapping::MappingApplyArgs,
) -> R<commands::mapping::MappingApplyResponse> {
    commands::mapping::apply_plan(a)
}

pub fn mapping_create_plan(
    _state: &HostState,
    a: commands::mapping::MappingCreateArgs,
) -> R<commands::mapping::MappingCreateResponse> {
    commands::mapping::create_plan(a)
}

pub fn mapping_check_gate(
    _state: &HostState,
    a: commands::mapping::MappingCheckGateArgs,
) -> R<commands::mapping::MappingCheckGateResponse> {
    commands::mapping::check_gate(a)
}
