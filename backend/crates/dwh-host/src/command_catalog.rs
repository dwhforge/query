//! Canonical Host RPC command catalog (ADR-0056 / ADR-0029).
//!
//! Single inventory for wire names, execution class, heavy lane, and
//! TypeScript request/response type names. Dispatch is the typed
//! [`crate::command_registry::REGISTRY`] (handlers in `handlers.rs`); this module is the
//! authoritative metadata SoT and is checked against every registration — do not maintain
//! a second list of command names in `main.rs` or Application.


/// How the connection loop schedules the command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExecClass {
    /// Run inline on the connection reader task (must stay short or lock-free).
    Inline,
    /// Detach immediately onto a worker / async task (e.g. llm_chat).
    AsyncDetach,
    /// Enqueue on the single heavy scheduler (DuckDB / long work).
    Heavy,
}

/// Heavy-scheduler lane (ADR-0031). Preview/Analysis supersede peers; Mutation is FIFO.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeavyLane {
    Preview,
    Analysis,
    Mutation,
}

#[derive(Debug, Clone, Copy)]
pub struct CommandMeta {
    pub name: &'static str,
    pub exec: ExecClass,
    pub lane: Option<HeavyLane>,
    /// Domain/project mutation (not merely DuckDB side effects).
    pub mutates: bool,
    /// Generated TypeScript request type name (`null` → no args / empty object).
    pub request_ts: &'static str,
    /// Generated TypeScript response type name.
    pub response_ts: &'static str,
}

impl CommandMeta {
    pub const fn heavy_lane(self) -> Option<HeavyLane> {
        self.lane
    }

    pub const fn is_heavy(self) -> bool {
        matches!(self.exec, ExecClass::Heavy)
    }

    pub const fn is_async_detach(self) -> bool {
        matches!(self.exec, ExecClass::AsyncDetach) || self.is_heavy()
    }
}

macro_rules! cmd {
    ($name:literal, $exec:expr, $lane:expr, $mutates:expr, $req:literal, $res:literal) => {
        CommandMeta {
            name: $name,
            exec: $exec,
            lane: $lane,
            mutates: $mutates,
            request_ts: $req,
            response_ts: $res,
        }
    };
}

use ExecClass::{AsyncDetach, Heavy, Inline};
use HeavyLane::{Analysis, Mutation, Preview};

/// Full public Host command inventory. Order is stable for fingerprinting.
pub static COMMANDS: &[CommandMeta] = &[
    // --- Graph / cancel / progress (lock-free or try_lock) ---
    cmd!("graph_project", Inline, None, false, "GraphProjectArgs", "GraphProjection"),
    cmd!("join_prepare_progress", Inline, None, false, "EmptyArgs", "JoinPrepareProgress"),
    cmd!("join_prepare_status", AsyncDetach, None, false, "JoinDiagArgs", "JoinPrepareStatus"),
    cmd!("cancel_running_query", Inline, None, false, "EmptyArgs", "boolean"),
    // --- LLM ---
    cmd!("get_llm_config", Inline, None, false, "EmptyArgs", "LlmPublicConfig"),
    cmd!("set_llm_config", Inline, None, true, "SetLlmArgs", "LlmPublicConfig"),
    cmd!("llm_chat", AsyncDetach, None, false, "LlmChatArgs", "LlmChatResult"),
    // --- Matching (non-heavy) ---
    cmd!("matching_caps", Inline, None, false, "EmptyArgs", "MatchingCapsDto"),
    cmd!("matching_retrieve", Inline, None, false, "MatchingRetrieveRequest", "MatchingRetrieveResult"),
    cmd!("matching_validate_llm_intake", Inline, None, false, "MatchingLlmIntakeArgs", "MatchingCandidate"),
    cmd!("matching_accept_draft", Inline, None, false, "MatchingDraftAcceptArgs", "MatchingDraftAcceptResult"),
    cmd!("matching_plan_commit", Inline, None, true, "MatchingPlanCommitArgs", "MatchingPlanCommitResult"),
    cmd!("matching_authorize_join_save", Inline, None, false, "MatchingAuthorizeJoinSaveArgs", "MatchingAuthorizeJoinSaveResult"),
    cmd!("matching_authorize_basic_save", Inline, None, false, "MatchingAuthorizeBasicSaveArgs", "MatchingAuthorizeJoinSaveResult"),
    cmd!("matching_auto_eligible", Inline, None, false, "MatchingAutoEligibleArgs", "MatchingAutoEligibleResult"),
    cmd!("matching_basic_auto_eligible", Inline, None, false, "MatchingBasicAutoEligibleArgs", "MatchingAutoEligibleResult"),
    cmd!("matching_run_cache_evict", Inline, None, true, "MatchingRunCacheEvictArgs", "MatchingRunCacheEvictResult"),
    cmd!("matching_register_run_candidates", Inline, None, true, "MatchingRegisterRunCandidatesArgs", "MatchingRegisterRunCandidatesResult"),
    // --- Heavy: preview ---
    cmd!("preview_workspace", Heavy, Some(Preview), false, "PreviewArgs", "PreviewResult"),
    cmd!("preview_pipeline", Heavy, Some(Preview), false, "PreviewArgs", "PreviewResult"),
    cmd!("describe_workspace", Heavy, Some(Preview), false, "PreviewArgs", "PreviewResult"),
    // --- Heavy: analysis ---
    cmd!("join_diagnostics", Heavy, Some(Analysis), false, "JoinDiagArgs", "JoinDiagnostics"),
    cmd!("join_key_near_miss", Heavy, Some(Analysis), false, "JoinDiagArgs", "JoinKeyNearMiss"),
    cmd!("explain_join_key", Heavy, Some(Analysis), false, "ExplainKeyArgs", "ExplainJoinKeyResult"),
    cmd!("explain_join_rows", Heavy, Some(Analysis), false, "ExplainArgs", "ExplainJoinRowsResult"),
    cmd!("blame_unmatched_key", Heavy, Some(Analysis), false, "BlameKeyArgs", "BlameUnmatchedKeyResult"),
    cmd!("join_key_fuzzy_suggest", Heavy, Some(Analysis), false, "JoinDiagArgs", "JoinKeyFuzzySuggestResult"),
    cmd!("key_map_fuzzy_suggest", AsyncDetach, None, false, "KeyMapFuzzyArgs", "KeyMapFuzzySuggest"),
    cmd!("matching_verify_join_tuples", Heavy, Some(Analysis), false, "JoinDiagArgs", "MatchingJoinTuplesVerified"),
    cmd!("matching_lookup_join_candidates", Heavy, Some(Analysis), false, "MatchingAcquireJoinArgs", "MatchingJoinLookupResult"),
    cmd!("matching_acquire_join", Heavy, Some(Analysis), false, "MatchingAcquireJoinArgs", "MatchingJoinSnapshot"),
    cmd!("matching_verify_join_candidates", Heavy, Some(Analysis), false, "MatchingAcquireJoinArgs", "MatchingJoinVerified"),
    cmd!("matching_dataset_estimate", Heavy, Some(Analysis), false, "MatchingDatasetArgs", "DatasetMatchingEstimate"),
    cmd!("matching_dataset_evaluate", Heavy, Some(Analysis), false, "MatchingDatasetArgs", "DatasetMatchingRun"),
    cmd!("matching_dataset_page", Heavy, Some(Analysis), false, "MatchingDatasetPageArgs", "DatasetMatchingPage"),
    cmd!("matching_dataset_candidates", Heavy, Some(Analysis), false, "MatchingDatasetPageArgs", "DatasetMatchingPage"),
    cmd!("matching_dataset_drop", Heavy, Some(Mutation), true, "MatchingDatasetPageArgs", "MatchingDatasetReleased"),
    cmd!("matching_dataset_decide", Heavy, Some(Mutation), true, "DatasetReviewRequest", "DatasetReviewStats"),
    cmd!("matching_dataset_confirm_clear", Heavy, Some(Mutation), true, "MatchingDatasetPageArgs", "DatasetReviewStats"),
    cmd!("matching_dataset_review_stats", Heavy, Some(Analysis), false, "MatchingDatasetPageArgs", "DatasetReviewStats"),
    cmd!("matching_dataset_approved_page", Heavy, Some(Analysis), false, "MatchingDatasetPageArgs", "DatasetApprovedMappingPage"),
    cmd!("matching_dataset_compare", Heavy, Some(Analysis), false, "MatchingDatasetPageArgs", "DatasetMatchingComparison"),
    cmd!("matching_progress_save", Heavy, Some(Mutation), true, "MatchingProgressArgs", "MatchingCheckpoint"),
    cmd!("matching_progress_restore", Heavy, Some(Mutation), false, "MatchingProgressArgs", "MatchingCheckpoint"),
    cmd!("matching_progress_list", Heavy, Some(Analysis), false, "MatchingProgressListArgs", "MatchingProgressSummary[]"),
    cmd!("matching_dataset_publish_source", Heavy, Some(Mutation), true, "MatchingPublishSourceArgs", "MatchingPublicationReceipt"),
    cmd!("matching_dataset_publication_history", Heavy, Some(Analysis), false, "MatchingDatasetPageArgs", "MatchingPublicationHistoryRow[]"),
    cmd!("prepare_join_inputs", Heavy, Some(Analysis), false, "JoinDiagArgs", "JoinPrepareResult"),
    cmd!("preview_prepared_join_side", Heavy, Some(Analysis), false, "PrepSideArgs", "PreviewResult"),
    cmd!("clear_join_prepare", Inline, None, false, "EmptyArgs", "boolean"),
    cmd!("install_dbt_venv", Heavy, Some(Analysis), true, "EmptyArgs", "DbtInstallResult"),
    // --- KeyMap R/W (heavy mutation) ---
    cmd!("read_key_map", Heavy, Some(Mutation), false, "KeyMapWhArgs", "KeyMapReadResult"),
    cmd!("write_key_map", Heavy, Some(Mutation), true, "KeyMapWhArgs", "KeyMapWriteResult"),
    // --- KeyMap seed / export sync ---
    cmd!("sync_key_maps_from_export", Inline, None, true, "SyncKeyMapsArgs", "SyncKeyMapsOut"),
    cmd!("push_key_map_to_export", Inline, None, true, "PushKeyMapArgs", "KeyMapSeedPushResult"),
    cmd!("remove_key_map_from_export", Inline, None, true, "RemoveKeyMapSeedArgs", "KeyMapSeedRemoveResult"),
    // --- Export / dbt ---
    cmd!("preview_dbt_model", Inline, None, false, "PreviewDbtArgs", "PreviewDbtModel"),
    cmd!("export_dbt", Inline, None, true, "ExportArgs", "ExportResult"),
    cmd!("parse_export", Inline, None, false, "PathArg", "DbtCommandOutcome"),
    cmd!("build_export", Inline, None, true, "PathArg", "DbtCommandOutcome"),
    cmd!("list_export_tree", Inline, None, false, "PathArg", "string[]"),
    // --- Postgres / import ---
    cmd!("list_postgres_objects", Inline, None, false, "ConnStrArgs", "PostgresObject[]"),
    cmd!("pg_import_fingerprint", Inline, None, false, "PgImportFingerprintArgs", "PgImportFingerprintResult"),
    cmd!("scan_postgres_import", Inline, None, false, "PgImportScanArgs", "PgImportScanHit[]"),
    cmd!("diagnose_postgres_mapping", Inline, None, false, "PgImportDiagnoseArgs", "MappingKeyDiagnosis"),
    cmd!("commit_pg_import", Inline, None, true, "PgImportCommitArgs", "PgImportOutcome"),
    cmd!("describe_postgres_object", Inline, None, false, "DescribeArgs", "PostgresColumn[]"),
    cmd!("test_postgres_connection", Inline, None, false, "ConnStrArgs", "null"),
    // --- References ---
    cmd!("reference_statuses", Inline, None, false, "ReferenceStatusesArgs", "ReferenceStatus[]"),
    cmd!("make_project_reference", Inline, None, false, "MakeReferenceArgs", "ProjectReference"),
    cmd!("relink_reference", Inline, None, false, "RelinkReferenceArgs", "ProjectReference"),
    cmd!("refresh_reference", Inline, None, false, "RefreshReferenceArgs", "ProjectReference"),
    cmd!("reference_consumers", Inline, None, false, "ReferenceConsumersArgs", "string[]"),
    cmd!("copy_referenced_object", Inline, None, true, "CopyReferencedArgs", "CopiedObject"),
    // --- Project / settings ---
    cmd!("save_project_tool", Inline, None, true, "SaveProjectArgs", "ProjectContext"),
    cmd!("save_project", Inline, None, true, "SaveProjectArgs", "ProjectContext"),
    cmd!("load_project", Inline, None, false, "LoadProjectArgs", "ProjectContext"),
    cmd!("get_last_project_path", Inline, None, false, "EmptyArgs", "string | null"),
    cmd!("get_app_settings", Inline, None, false, "EmptyArgs", "AppSettings"),
    cmd!("set_app_settings", Inline, None, true, "SetAppSettingsArgs", "null"),
    cmd!("dbt_setup_status", Inline, None, false, "EmptyArgs", "DbtSetupStatus"),
    cmd!("dbt_install_script", Inline, None, false, "EmptyArgs", "DbtInstallScript"),
    cmd!("get_global_connections", Inline, None, false, "EmptyArgs", "ConnectionDef[]"),
    cmd!("set_global_connections", Inline, None, true, "GlobalConnectionsArgs", "null"),
    cmd!("load_demo_workspace", Inline, None, false, "DemoArgs", "Workspace"),
    cmd!("load_sample_workspace", Inline, None, false, "EmptyArgs", "Workspace"),
    cmd!("list_help_labs", Inline, None, false, "EmptyArgs", "HelpLabCard[]"),
    // --- Query editing (domain mutation; no DuckDB) ---
    cmd!("query_edit", Inline, None, true, "QueryEditArgs", "QueryEditResponse"),
    // --- Mapping domain authority (ADR-0056 Phase D; pure document computation, no DuckDB) ---
    cmd!("mapping_tuple_plan", Inline, None, false, "MappingTuplePlanArgs", "MappingTuplePlanResponse"),
    cmd!("mapping_apply_plan", Inline, None, true, "MappingApplyArgs", "MappingApplyResponse"),
    cmd!("mapping_create_plan", Inline, None, true, "MappingCreateArgs", "MappingCreateResponse"),
    cmd!("mapping_check_gate", Inline, None, true, "MappingCheckGateArgs", "MappingCheckGateResponse"),
    // --- API compatibility ---
    cmd!("host_api_info", Inline, None, false, "EmptyArgs", "HostApiInfo"),
];

pub fn lookup(name: &str) -> Option<&'static CommandMeta> {
    COMMANDS.iter().find(|c| c.name == name)
}

pub fn is_heavy_rpc(cmd: &str) -> bool {
    lookup(cmd).map(|c| c.is_heavy()).unwrap_or(false)
}

pub fn heavy_lane(cmd: &str) -> Option<HeavyLane> {
    lookup(cmd).and_then(|c| c.lane)
}

pub fn is_async_detach(cmd: &str) -> bool {
    lookup(cmd).map(|c| c.is_async_detach()).unwrap_or(false)
}

/// Commands the transport may run directly on the connection reader task
/// (non-blocking: no `db` lock, no I/O). They must stay readable while heavy
/// work holds DuckDB — `cancel_running_query` is the contract (ADR-0031).
pub fn is_reader_inline(cmd: &str) -> bool {
    matches!(cmd, "cancel_running_query" | "join_prepare_progress")
}

/// Commands whose `HostState::dispatch` arm never takes the `db` mutex
/// (`join_prepare_status` only `try_lock`s). They may run on the blocking pool
/// without queueing behind DuckDB-contending requests. Verified by
/// `db_free_commands_do_not_wait_on_db` in `api.rs`.
pub fn is_db_free(cmd: &str) -> bool {
    matches!(
        cmd,
        "graph_project"
            | "query_edit"
            | "mapping_tuple_plan"
            | "mapping_apply_plan"
            | "mapping_create_plan"
            | "mapping_check_gate"
            | "host_api_info"
            | "join_prepare_progress"
            | "join_prepare_status"
            | "cancel_running_query"
            | "matching_run_cache_evict"
            | "matching_register_run_candidates"
            | "get_llm_config"
            | "set_llm_config"
            | "llm_chat"
            | "matching_caps"
            | "matching_retrieve"
            | "matching_validate_llm_intake"
            | "matching_accept_draft"
            | "matching_plan_commit"
            | "matching_authorize_join_save"
            | "matching_authorize_basic_save"
            | "matching_auto_eligible"
            | "matching_basic_auto_eligible"
    )
}

/// Commands that block on external network I/O (not DuckDB). The transport bounds
/// them separately so they cannot starve DuckDB-adjacent or polled requests.
pub fn is_external_io(cmd: &str) -> bool {
    matches!(cmd, "llm_chat")
}

/// FNV-1a 64 — explicit algorithm so the fingerprint is stable across Rust releases and
/// platforms (`DefaultHasher` is documented as unspecified and may change).
struct Fnv1a(u64);

impl Fnv1a {
    fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }
    fn bytes(&mut self, bytes: &[u8]) {
        for b in bytes {
            self.0 ^= u64::from(*b);
            self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    /// Length-delimited so adjacent fields cannot alias.
    fn field(&mut self, s: &str) {
        self.bytes(&(s.len() as u64).to_le_bytes());
        self.bytes(s.as_bytes());
    }
}

/// Hash command metadata only (names, TS type *names*, exec class). Does **not**
/// include DTO field shapes — use [`compute_wire_fingerprint`] for the public SoT.
fn hash_command_meta(h: &mut Fnv1a) {
    h.field(&format!("proto:{}", crate::dto::HOST_RPC_PROTOCOL_VERSION));
    for c in COMMANDS {
        h.field(c.name);
        h.field(c.request_ts);
        h.field(c.response_ts);
        h.bytes(&[c.exec as u8, u8::from(c.mutates)]);
        h.bytes(&[match c.lane {
            None => 0u8,
            Some(Preview) => 1,
            Some(Analysis) => 2,
            Some(Mutation) => 3,
        }]);
    }
}

/// Canonicalize a generated ts-rs file so incidental whitespace / headers do not
/// churn the fingerprint. Keeps `export type` / enum bodies that define the wire.
pub fn canonicalize_ts_contract(src: &str) -> String {
    let mut out = String::with_capacity(src.len());
    for line in src.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with("/*") || t.starts_with("*") || t.starts_with("//") {
            continue;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(t);
    }
    out
}

/// Full public wire fingerprint: protocol + command meta + contents of every
/// referenced generated TypeScript DTO under `contracts_dir`.
///
/// Called by `export-ts-host` after writing DTOs. The Host runtime returns the
/// committed const from [`api_fingerprint`] (must match this value).
pub fn compute_wire_fingerprint(contracts_dir: &std::path::Path) -> String {
    let mut h = Fnv1a::new();
    hash_command_meta(&mut h);
    let mut types: std::collections::BTreeSet<&str> = std::collections::BTreeSet::new();
    for c in COMMANDS {
        for t in [c.request_ts, c.response_ts] {
            let elem = elem_ts(t);
            if !is_builtin_ts(elem) {
                types.insert(elem);
            }
        }
    }
    for t in types {
        h.field(t);
        let path = contracts_dir.join(format!("{t}.ts"));
        let body = std::fs::read_to_string(&path).unwrap_or_default();
        h.field(&canonicalize_ts_contract(&body));
    }
    format!("hcf_{:016x}", h.0)
}

/// Runtime fingerprint compared by clients at `host_api_info`.
///
/// Prefers the export-generated const (includes DTO field bodies). Falls back to
/// command-meta-only hash when the generated file is absent (unit-test crates).
pub fn api_fingerprint() -> String {
    option_env!("DWH_HOST_API_FINGERPRINT")
        .map(str::to_string)
        .or_else(|| {
            let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/generated/api_fingerprint.txt");
            std::fs::read_to_string(path)
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| s.starts_with("hcf_"))
        })
        .unwrap_or_else(|| {
            let mut h = Fnv1a::new();
            hash_command_meta(&mut h);
            format!("hcf_{:016x}", h.0)
        })
}

/// Primitive / structural TS type expressions that never need an import.
fn is_builtin_ts(t: &str) -> bool {
    matches!(
        t,
        "boolean" | "string" | "string | null" | "null" | "JsonValue" | "UntypedArgs"
    )
}

/// Element type of an `X[]` expression (or the name itself).
fn elem_ts(t: &str) -> &str {
    t.strip_suffix("[]").unwrap_or(t)
}

/// Generate `packages/contracts/commands.ts` assuming every catalog type has a
/// generated ts-rs DTO (used by tests; see [`generate_commands_ts_with`]).
pub fn generate_commands_ts() -> String {
    generate_commands_ts_with(&|_| true)
}

/// Generate `packages/contracts/commands.ts`.
///
/// `is_generated(name)` reports whether a ts-rs file exists for a catalog type name.
/// Catalog names that have no generated DTO yet degrade to `UntypedArgs` (requests) /
/// `JsonValue` (responses) — a documented, shrinking exception list emitted in the
/// header as `UNTYPED_HOST_COMMAND_TYPES`. Typed DTOs are NEVER hand-written here.
pub fn generate_commands_ts_with(is_generated: &dyn Fn(&str) -> bool) -> String {
    let resolve = |t: &'static str, untyped: &'static str| -> (String, Option<&'static str>) {
        let elem = elem_ts(t);
        if is_builtin_ts(elem) || is_generated(elem) {
            (ts_type_expr(t), None)
        } else {
            (untyped.to_string(), Some(elem))
        }
    };

    let mut imports: Vec<&str> = Vec::new();
    let mut untyped: Vec<(&str, &str)> = Vec::new();
    let mut map_lines = String::new();
    for c in COMMANDS {
        let (req, req_missing) = resolve(c.request_ts, "UntypedArgs");
        let (res, res_missing) = resolve(c.response_ts, "JsonValue");
        for t in [c.request_ts, c.response_ts] {
            let elem = elem_ts(t);
            if !is_builtin_ts(elem) && is_generated(elem) {
                imports.push(elem);
            }
        }
        for m in [req_missing, res_missing].into_iter().flatten() {
            untyped.push((c.name, m));
        }
        map_lines.push_str(&format!(
            "  {name}: {{ request: {req}; response: {res} }};\n",
            name = c.name
        ));
    }
    imports.sort_unstable();
    imports.dedup();

    let mut out = String::from(
        "/* eslint-disable */\n/**\n * Generated from Rust `dwh_host::command_catalog` (ADR-0056).\n * Do not edit by hand — regenerate via `scripts/export-ts-types.sh`.\n */\n",
    );
    if !imports.is_empty() {
        out.push_str("import type {\n");
        for name in &imports {
            out.push_str(&format!("  {name},\n"));
        }
        out.push_str("} from \"./index\";\n\n");
    }
    out.push_str(
        "/** Dynamic JSON payload (SQL rows, opaque tool output). Documented exception. */\n\
         export type JsonValue = unknown;\n\n\
         /** Request DTO not yet generated from Rust (exception register: see UNTYPED_HOST_COMMAND_TYPES). */\n\
         export type UntypedArgs = object;\n\n",
    );
    out.push_str("/** Catalog commands whose request/response DTO has no generated ts-rs type yet. */\n");
    out.push_str("export const UNTYPED_HOST_COMMAND_TYPES: ReadonlyArray<readonly [command: string, tsType: string]> = [\n");
    for (cmd, ty) in &untyped {
        out.push_str(&format!("  [\"{cmd}\", \"{ty}\"],\n"));
    }
    out.push_str("];\n\n");
    out.push_str("export type HostCommandMap = {\n");
    out.push_str(&map_lines);
    out.push_str(
        "};\n\n\
         export type HostCommandName = keyof HostCommandMap;\n\n\
         export type HostCommandRequest<C extends HostCommandName> = HostCommandMap[C][\"request\"];\n\
         export type HostCommandResponse<C extends HostCommandName> = HostCommandMap[C][\"response\"];\n\n",
    );
    out.push_str(&format!(
        "/** RPC protocol version for framed JSON-RPC (not project format_version). */\n\
         export const HOST_RPC_PROTOCOL_VERSION = {proto} as const;\n\n\
         /** Fingerprint of the Rust command catalog — clients detect incompatible Hosts. */\n\
         export const HOST_API_FINGERPRINT = \"{fp}\" as const;\n",
        proto = crate::dto::HOST_RPC_PROTOCOL_VERSION,
        fp = api_fingerprint(),
    ));
    out
}

fn ts_type_expr(name: &str) -> String {
    match name {
        "boolean" => "boolean".into(),
        "string" => "string".into(),
        "string | null" => "(string | null)".into(),
        "null" => "null".into(),
        "JsonValue" => "JsonValue".into(),
        "EmptyArgs" => "EmptyArgs".into(),
        other if other.ends_with("[]") => {
            let elem = other.trim_end_matches("[]");
            format!("{elem}[]")
        }
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_has_unique_names() {
        let mut names: Vec<&str> = COMMANDS.iter().map(|c| c.name).collect();
        let before = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(before, names.len(), "duplicate command names in COMMANDS");
    }

    #[test]
    fn heavy_predicates_agree() {
        for c in COMMANDS {
            if c.is_heavy() {
                assert!(c.lane.is_some(), "{} heavy without lane", c.name);
            } else {
                assert!(c.lane.is_none() || c.exec == AsyncDetach, "{}", c.name);
            }
        }
    }

    #[test]
    fn transport_classes_reference_catalog_commands() {
        for name in [
            "cancel_running_query",
            "join_prepare_progress",
            "graph_project",
            "query_edit",
            "mapping_tuple_plan",
            "mapping_apply_plan",
            "mapping_create_plan",
            "mapping_check_gate",
            "llm_chat",
            "join_prepare_status",
        ] {
            assert!(lookup(name).is_some(), "{name} missing from catalog");
        }
        for c in COMMANDS {
            if is_reader_inline(c.name) {
                assert!(is_db_free(c.name), "{} reader-inline but not db-free", c.name);
                assert!(!c.is_async_detach(), "{}", c.name);
            }
            if c.is_heavy() {
                assert!(!is_db_free(c.name), "{} heavy yet db-free", c.name);
            }
        }
    }

    #[test]
    fn heavy_lanes_match_adr_0031() {
        assert_eq!(heavy_lane("preview_workspace"), Some(Preview));
        assert_eq!(heavy_lane("describe_workspace"), Some(Preview));
        assert_eq!(heavy_lane("write_key_map"), Some(Mutation));
        assert_eq!(heavy_lane("matching_dataset_decide"), Some(Mutation));
        assert_eq!(heavy_lane("prepare_join_inputs"), Some(Analysis));
        assert_eq!(heavy_lane("join_key_fuzzy_suggest"), Some(Analysis));
        assert!(is_heavy_rpc("join_key_fuzzy_suggest"));
        assert!(is_async_detach("llm_chat"));
        assert!(!is_heavy_rpc("llm_chat"));
        assert!(!is_async_detach("cancel_running_query"));
    }

    #[test]
    fn fingerprint_changes_with_the_contract_fields() {
        // Pin the algorithm: a future refactor must not silently change the wire fingerprint
        // without regenerating contracts (clients compare it to HOST_API_FINGERPRINT).
        let mut a = Fnv1a::new();
        a.field("x");
        let mut b = Fnv1a::new();
        b.field("x");
        b.field("");
        assert_ne!(a.0, b.0);
        let mut e = Fnv1a::new();
        e.bytes(b"a");
        assert_eq!(e.0, 0xaf63_dc4c_8601_ec8c, "FNV-1a 64 of \"a\"");
    }

    #[test]
    fn fingerprint_stable() {
        let a = api_fingerprint();
        let b = api_fingerprint();
        assert_eq!(a, b);
        assert!(a.starts_with("hcf_"));
    }

    #[test]
    fn wire_fingerprint_includes_dto_field_bodies() {
        let dir = tempfile_contracts();
        let path = dir.join("EmptyArgs.ts");
        std::fs::write(
            &path,
            "/* eslint-disable */\nexport type EmptyArgs = Record<string, never>;\n",
        )
        .unwrap();
        let a = compute_wire_fingerprint(&dir);
        std::fs::write(
            &path,
            "/* eslint-disable */\nexport type EmptyArgs = { unused?: boolean };\n",
        )
        .unwrap();
        let b = compute_wire_fingerprint(&dir);
        assert_ne!(a, b, "changing a public DTO field body must change the fingerprint");
        let c = compute_wire_fingerprint(&dir);
        assert_eq!(b, c, "identical regenerate must be stable");
    }

    fn tempfile_contracts() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "dwh-fp-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
}
