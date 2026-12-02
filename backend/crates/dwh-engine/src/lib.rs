mod apply_multi_output_exec;
mod arrow_json;
mod compile;
mod export_e2e;
mod extensions;
mod join_diagnostics;
mod join_fuzzy;
mod join_lens;
mod join_near_miss;
mod join_prepare;
mod matching_join;
mod matching_dataset;
mod matching_semantic;
mod matching_progress;
mod matching_publication;
mod key_map_delta;
mod key_map_fuzzy;
mod key_map_write;
#[cfg(test)]
mod key_map_pg_integ;
mod key_match;
mod matching;
mod mapping_tuple_plan;
mod mapping_check_remap;
#[cfg(test)]
mod key_match_bench;
mod load_seeds;
mod postgres_catalog;
mod preview;
mod join_key_pages;
mod query_map_validate;
mod secrets;
mod session;
mod session_limits;

pub use extensions::{
    duckdb_platform, duckdb_version_tag, extensions_dir_display, parquet_available,
    path_needs_httpfs, set_extensions_dir,
};
pub use join_key_pages::{join_key_page, JoinKeyPage, JoinKeyCount, JOIN_KEY_PAGE_MAX};
pub use join_diagnostics::{
    join_diagnostics, join_diagnostics_with_limit, JoinDiagSample, JoinDiagnostics,
    JOIN_DIAG_SAMPLE_LIMIT,
};
pub use join_lens::{
    blame_unmatched_key, explain_join_key, explain_join_rows, fingerprint_key,
    BlameUnmatchedKeyResult, ExplainJoinKeyResult, ExplainJoinRowsResult, JoinKeySide,
    JoinKeyTuple, JoinRowExplanation, JOIN_LENS_KEY_SAMPLE_LIMIT, JOIN_LENS_MAX_KEYS,
    JOIN_LENS_MAX_MATCHES,
};
pub use join_fuzzy::{
    join_key_fuzzy_suggest, join_key_fuzzy_suggest_on, join_key_fuzzy_suggest_with_tuple,
    FuzzyAliasExample, FuzzyChatContext, FuzzyFieldSample, FuzzyKeySample, JoinKeyFuzzySuggest,
    JoinTupleCandidate, JoinTupleReport, JoinTupleRequest, JoinTupleSource, JoinTupleValue,
};
pub use join_near_miss::{
    join_key_near_miss, JoinKeyNearMiss, NearMissHypothesis, NearMissSide,
};
pub use join_prepare::{
    clear_join_prepare, clear_prepare_progress, ensure_join_sides_materialized,
    format_prepare_hint, get_prepare_progress, join_prepare_status, prepare_join_inputs,
    prepare_join_inputs_with_progress, preview_prepared_join_side,
    preview_prepared_join_side_filtered, set_prepare_progress,
    JoinPrepareProgress, JoinPrepareResult, JoinPrepareStatus,
};
pub use key_map_fuzzy::{key_map_fuzzy_suggest, KeyMapFuzzySuggest, KeyMapMatchSource};
pub use matching_join::{acquire_matching_join, MatchingJoinAcquisition, MatchingJoinScope, MatchingJoinTarget};
pub use matching_semantic::{
    SemanticPrepareRequest,SemanticRunReceipt,SemanticCandidatesRequest,SemanticCandidate,
    SemanticCandidatePage,SemanticVerifyRequest,SemanticVerification,SemanticDecisionRequest,
    SemanticApprovedRow,SemanticRunArgs,SemanticCheckpointRequest,SemanticCheckpointSummary,
    SemanticLeftPageRequest,SemanticLeftPage,
    semantic_prepare_run,semantic_candidates,semantic_verify,semantic_decide,semantic_left_page,
    semantic_approved,semantic_finalize,semantic_drop,semantic_checkpoint,semantic_restore,
    semantic_discard_checkpoint,semantic_list_checkpoints,
};
pub use matching_dataset::{
    DatasetMatchingProgress, start_progressive_dataset_matching, advance_progressive_dataset_matching,
    DatasetMatchingRequest, DatasetMatchingEstimate, DatasetMatchingRun, DatasetMatchingPage,
    DatasetMatchRow, estimate_dataset_matching, evaluate_dataset_matching,
    dataset_matching_page, dataset_matching_candidates, drop_dataset_matching_run,
    DatasetReviewRequest, DatasetReviewStats, dataset_matching_decide,
    dataset_matching_confirm_unambiguous, dataset_matching_review_stats,
    DatasetApprovedMappingPage, DatasetApprovedMappingRow, dataset_matching_approved_page,
    DatasetMatchingComparison, compare_dataset_matching,
};
pub use matching_progress::{MatchingCheckpoint, MatchingCheckpointPlan, MatchingProgressSummary,
    checkpoint_dataset_matching, restore_dataset_matching, list_matching_progress,
    checkpoint_paused_dataset_matching, restore_paused_dataset_matching, discard_paused_dataset_matching, MatchingPausedRestore};
pub use matching_publication::{MatchingPublicationReceipt,
    ensure_matching_publication_journal, publish_confirmed_source,
    MatchingPublicationHistoryRow, matching_publication_history};
pub use key_match::{FuzzyPair, KeyMatchOptions};
pub use matching::{
    matching_pair_evidence, accept_draft_decision, advanced_auto_eligible_proposal_ids,
    authorize_decisions_against_evidence, build_final_diff, bulk_saveable, classify_merge,
    commit_blocked_reason, detect_proposal_conflicts, gate_commit_write_policy, map_key_token,
    map_row_exists, matching_persist_plan_fingerprint, matching_retrieve, merge_items_to_dirty_delta,
    plan_bulk_confirm, summarize_final_diff, unresolved_from_proposals, validate_llm_intake,
    LlmIntakeRequest, MatchingAmbiguityPolicy, MatchingCandidate, MatchingCandidateObservation,
    MatchingCandidateScore, MatchingConfirmMode, MatchingDecision, MatchingDecisionKind,
    MatchingFieldRole, MatchingFinalDiffKind, MatchingFinalDiffRow, MatchingFinalDiffSummary,
    MatchingMapRowSnapshot, MatchingMergeItem, MatchingMergeOutcome, MatchingScoreEdge,
    MatchingPlan, MatchingPlanComparison, MatchingProposal, MatchingProposalState,
    MatchingProvenance, MatchingRetrieveRequest, MatchingRetrieveResult, MatchingRunMetrics,
    MatchingRunMode, MatchingScopeKind, MatchingSourceRow, MatchingTargetRow,
    MatchingValidateError, MaterializedDecision, LLM_CANDIDATES_PER_KEY, LLM_RETRIES_PER_REQUEST,
    LOCAL_TARGET_UNIVERSE_ROWS, MASS_RUN_UNIQUE_KEYS, MATCHING_AMBIGUITY_GAP,
    MATCHING_HIGH_CONFIDENCE_SCORE, MAX_LLM_CALLS_PER_RUN, PARALLEL_LLM_REQUESTS,
    RETRIEVAL_SHORTLIST_PER_KEY, TRIAL_UNIQUE_KEYS,
};
pub use mapping_check_remap::{
    confirm_frozen_check_remap, dirty_delta_from_frozen_remap, unrelated_draft_blocks_confirm,
    ConfirmRemapPlan, OpenTabDraft,
};
pub use mapping_tuple_plan::{
    confirm_tuple_mapping, plan_batch_tuple_mapping, plan_tuple_mapping, resolve_tuple_mapping,
    tuple_identity, tuple_mapping_block, TupleMappingPlan, TupleMappingResolution,
    TupleMappingSelection,
};
pub use key_map_delta::{
    validate_mapping_delta, KeyMapDirtyBaseline, KeyMapDirtyDelta, ValidatedMappingDelta,
};
pub use key_map_write::{
    key_map_content_hash, read_key_map, read_key_map_from_postgres, read_key_map_paged,
    read_key_map_with_hash, write_key_map, write_key_map_delta_to_postgres,
    write_key_map_to_postgres, write_key_map_with_delta, write_key_map_with_expected,
    KeyMapReadQuery, KeyMapReadResult, KeyMapWriteResult,
};
pub use compile::{
    collect_sql_model_schemas, compile_ctes_for_execution, compile_ctes_from,
    compile_focus_sql, compile_focus_sql_for_execution, prepare_operation, prepare_workspace,
    validate_prepared, PreparedWorkspace,
};
pub use load_seeds::{collect_load_seeds, LoadSeedDiagnostic, LoadSeedsResult};
pub use postgres_catalog::{
    describe_postgres_object, diagnose_mapping_relation, list_postgres_objects,
    scan_postgres_import, test_postgres_connection, PostgresColumn, PostgresObject,
};
pub use preview::{
    describe_workspace, preview_pipeline, preview_workspace, preview_workspace_limited,
    ColumnMetadata, PreviewResult, PREVIEW_SAMPLE_LIMIT,
};
pub use session::{DbSession, QueryCancelHandle};
pub use session_limits::{
    map_engine_error, resolve_memory_limit, resolve_temp_directory, ENV_MEMORY, ENV_TEMP,
    PREVIEW_CANCELLED_MESSAGE,
};
pub use dwh_pipeline::{DomainError, DomainErrorKind};
