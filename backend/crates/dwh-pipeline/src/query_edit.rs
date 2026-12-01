//! Authoritative Query Editing domain (ADR-0056 Phase C, ADR-0032).
//!
//! Pure, snapshot-bound edits of a [`Project`]'s Queries. No DuckDB, no I/O, no async.
//! Ported faithfully from `packages/application/src/queries/{operations,service}.ts`;
//! graph dependency closures reuse [`crate::graph_authoring`] instead of re-deriving them.
//!
//! Every operation takes the input snapshot by reference and returns a *new* snapshot in
//! [`QueryEditResult`]; the caller binds its next edit to `result.project`.
//!
//! Revision semantics (`service.ts`): `expected_revision` is a *target Query definition token*
//! (see [`query_revision`]), not a whole-workspace freshness claim. Domain validation runs first
//! and wins over a stale revision (same order as TypeScript).

use crate::file_path::FilePathKind;
use crate::graph_authoring::{project_graph_with_roots, step_dependencies, target_key};
use crate::mapping_check::MappingCheckProjection;
use crate::model::{
    JoinType, KeyMapStorage, ObjectKind, ObjectTarget, QueryDef, TransformationStep, Workspace,
};
use crate::project::{CanvasLayout, Project, SourceDef, SourceKind};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use ts_rs::TS;

/// Stable Help Lab quality query id (mirror of `queries/qualityIds.ts`).
pub const QUALITY_JOIN: &str = "quality_joined";

// ---------------------------------------------------------------------------
// Wire types
// ---------------------------------------------------------------------------

/// UI selection a navigation hint refers to / is computed from.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Default, TS)]
#[serde(rename_all = "camelCase")]
pub struct QuerySelection {
    #[serde(default)]
    pub query_id: Option<String>,
    #[serde(default)]
    #[ts(type = "number | null")]
    pub step_index: Option<usize>,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum QueryEditErrorCode {
    InvalidQueryId,
    DuplicateQueryId,
    QueryNotFound,
    InvalidReference,
    SelfJoin,
    InvalidStepIndex,
    RootRequired,
    StaleQuery,
    QueryInUse,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, TS)]
#[serde(rename_all = "camelCase")]
pub struct QueryEditError {
    pub code: QueryEditErrorCode,
    pub message: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, TS)]
#[serde(rename_all = "PascalCase")]
#[ts(rename_all = "PascalCase")]
pub enum RemovalOperation {
    Join,
    Append,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum RemovalAction {
    RemoveStep,
    RemoveInput,
}

/// What deleting a Query does to a consuming Join/Append step.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, TS)]
#[serde(rename_all = "camelCase")]
pub struct QueryRemovalConsequence {
    pub query_id: String,
    pub query_name: String,
    #[ts(type = "number")]
    pub step_index: usize,
    pub operation: RemovalOperation,
    pub action: RemovalAction,
}

/// Successful edit (`ok: true`).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
pub struct QueryEditSuccess {
    #[ts(type = "true")]
    pub ok: bool,
    pub project: Project,
    pub changed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub navigation: Option<QuerySelection>,
}

/// Refused edit (`ok: false`); `project` is the unchanged input snapshot.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
pub struct QueryEditFailure {
    #[ts(type = "false")]
    pub ok: bool,
    pub project: Project,
    pub error: QueryEditError,
}

/// TS `QueryEditResult`: discriminated by `ok`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
#[serde(untagged)]
pub enum QueryEditResult {
    Ok(QueryEditSuccess),
    Err(QueryEditFailure),
}

impl QueryEditResult {
    pub fn is_ok(&self) -> bool {
        matches!(self, Self::Ok(_))
    }
    pub fn project(&self) -> &Project {
        match self {
            Self::Ok(s) => &s.project,
            Self::Err(f) => &f.project,
        }
    }
    pub fn error(&self) -> Option<&QueryEditError> {
        match self {
            Self::Err(f) => Some(&f.error),
            Self::Ok(_) => None,
        }
    }
    pub fn changed(&self) -> bool {
        matches!(self, Self::Ok(s) if s.changed)
    }
    pub fn navigation(&self) -> Option<&QuerySelection> {
        match self {
            Self::Ok(s) => s.navigation.as_ref(),
            Self::Err(_) => None,
        }
    }
}

/// Successful pure inspection of a prospective Query removal.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, TS)]
#[serde(rename_all = "camelCase")]
pub struct PrepareRemoveQueryOk {
    #[ts(type = "true")]
    pub ok: bool,
    pub query_name: String,
    pub consequences: Vec<QueryRemovalConsequence>,
    /// Graph-wide token to pass back as `expectedRemovalRevision` on `removeQuery`.
    pub revision: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
#[serde(untagged)]
pub enum PrepareRemoveQueryResult {
    Ok(PrepareRemoveQueryOk),
    Err(QueryEditFailure),
}

/// One `{left, right}` ON key pair as typed by the editor.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, TS)]
pub struct JoinKeyPair {
    pub left: String,
    pub right: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum QueryEdgeKind {
    Join,
    From,
    Append,
}

/// Explicit Query edit. Wire: `{ "op": "applyJoin", ...camelCase fields }`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
#[serde(tag = "op", rename_all = "camelCase")]
#[ts(tag = "op", rename_all = "camelCase")]
pub enum QueryEditOp {
    #[serde(rename_all = "camelCase")]
    DeriveQuery { query_id: String },
    #[serde(rename_all = "camelCase")]
    PrepareRemove { query_id: String },
    /// Read-only: the [`query_revision`] token for `query_id` (`None` when missing/ambiguous).
    #[serde(rename_all = "camelCase")]
    Revision { query_id: String },
    #[serde(rename_all = "camelCase")]
    RemoveQuery {
        query_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        selection: Option<QuerySelection>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        expected_removal_revision: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    RemoveEdge {
        query_id: String,
        kind: QueryEdgeKind,
        other: ObjectTarget,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional, type = "number")]
        step_index: Option<usize>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        selection: Option<QuerySelection>,
    },
    #[serde(rename_all = "camelCase")]
    ApplyJoin {
        query_id: String,
        right: ObjectTarget,
        /// Empty / all-blank pairs are intentional: Join with empty ON keys.
        pairs: Vec<JoinKeyPair>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional)]
        join_type: Option<JoinType>,
    },
    #[serde(rename_all = "camelCase")]
    ReplaceStep {
        query_id: String,
        #[ts(type = "number")]
        index: usize,
        step: TransformationStep,
    },
    #[serde(rename_all = "camelCase")]
    MoveStep {
        query_id: String,
        #[ts(type = "number")]
        index: usize,
        #[ts(type = "-1 | 1")]
        direction: i8,
    },
    #[serde(rename_all = "camelCase")]
    AppendStep {
        query_id: String,
        step: TransformationStep,
    },
    #[serde(rename_all = "camelCase")]
    RemoveStep {
        query_id: String,
        #[ts(type = "number")]
        index: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[ts(optional, type = "number | null")]
        selected_index: Option<usize>,
    },
}

impl QueryEditOp {
    /// Target Query the revision token is bound to.
    pub fn query_id(&self) -> &str {
        match self {
            Self::DeriveQuery { query_id }
            | Self::PrepareRemove { query_id }
            | Self::Revision { query_id }
            | Self::RemoveQuery { query_id, .. }
            | Self::RemoveEdge { query_id, .. }
            | Self::ApplyJoin { query_id, .. }
            | Self::ReplaceStep { query_id, .. }
            | Self::MoveStep { query_id, .. }
            | Self::AppendStep { query_id, .. }
            | Self::RemoveStep { query_id, .. } => query_id,
        }
    }
}

/// Host / SDK request: one op against one project snapshot.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
pub struct QueryEditArgs {
    pub project: Project,
    /// [`query_revision`] of the target Query when the edit was prepared (not for `prepareRemove`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub expected_revision: Option<String>,
    pub op: QueryEditOp,
}

/// Single response envelope for every op (inspection and mutation).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(tag = "kind", rename_all = "camelCase")]
pub enum QueryEditResponse {
    Edit(QueryEditResult),
    PrepareRemove(PrepareRemoveQueryResult),
    /// Answer to [`QueryEditOp::Revision`]; token is `null` when the Query is missing or ambiguous.
    Revision { revision: Option<String> },
}

// ---------------------------------------------------------------------------
// Revisions
// ---------------------------------------------------------------------------

/// Target definition token, not a whole-workspace or warehouse freshness claim.
/// `None` unless exactly one Query has `query_id`.
pub fn query_revision(project: &Project, query_id: &str) -> Option<String> {
    let mut matches = project.workspace.queries.iter().filter(|q| q.id == query_id);
    let query = matches.next()?;
    if matches.next().is_some() {
        return None;
    }
    serde_json::to_string(&serde_json::json!([project.id, project.project_uid, query])).ok()
}

/// Deletion confirmation covers the graph, not just the deleted definition.
fn removal_revision(project: &Project, query_id: &str) -> String {
    serde_json::to_string(&serde_json::json!([
        project.id,
        project.project_uid,
        query_id,
        project.workspace.queries,
        project.workspace.key_maps,
        project.mapping_checks,
        project.outputs,
    ]))
    .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// Entry point (service.ts)
// ---------------------------------------------------------------------------

/// Run one op and, for mutating ops, validate `expected_revision` (service.ts `run`).
pub fn query_edit(args: QueryEditArgs) -> QueryEditResponse {
    let QueryEditArgs { project, expected_revision, op } = args;
    if let QueryEditOp::PrepareRemove { query_id } = &op {
        return QueryEditResponse::PrepareRemove(prepare_remove_query(&project, query_id));
    }
    if let QueryEditOp::Revision { query_id } = &op {
        return QueryEditResponse::Revision { revision: query_revision(&project, query_id) };
    }
    let query_id = op.query_id().to_owned();
    let result = match op {
        QueryEditOp::DeriveQuery { query_id } => derive_query(&project, &query_id),
        QueryEditOp::PrepareRemove { .. } | QueryEditOp::Revision { .. } => {
            unreachable!("handled above")
        }
        QueryEditOp::RemoveQuery { query_id, selection, expected_removal_revision } => {
            remove_query(&project, &query_id, selection.as_ref(), expected_removal_revision.as_deref())
        }
        QueryEditOp::RemoveEdge { query_id, kind, other, step_index, selection } => {
            remove_edge(&project, &query_id, kind, &other, step_index, selection.as_ref())
        }
        QueryEditOp::ApplyJoin { query_id, right, pairs, join_type } => {
            apply_join(&project, &query_id, &right, &pairs, join_type)
        }
        QueryEditOp::ReplaceStep { query_id, index, step } => {
            replace_step(&project, &query_id, index, step)
        }
        QueryEditOp::MoveStep { query_id, index, direction } => {
            move_step(&project, &query_id, index, direction)
        }
        QueryEditOp::AppendStep { query_id, step } => append_step(&project, &query_id, step),
        QueryEditOp::RemoveStep { query_id, index, selected_index } => {
            remove_step(&project, &query_id, index, selected_index)
        }
    };
    // Domain validation is authoritative and wins over staleness.
    if !result.is_ok() {
        return QueryEditResponse::Edit(result);
    }
    if let Some(expected) = expected_revision.as_deref() {
        if query_revision(&project, &query_id).as_deref() != Some(expected) {
            return QueryEditResponse::Edit(failure(
                &project,
                QueryEditErrorCode::StaleQuery,
                "Query changed since this edit was prepared. Refresh the target and retry.",
            ));
        }
    }
    QueryEditResponse::Edit(result)
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn valid_id(id: &str) -> bool {
    !id.trim().is_empty() && id == id.trim() && !id.starts_with("xref:")
}

fn err(code: QueryEditErrorCode, message: impl Into<String>) -> QueryEditError {
    QueryEditError { code, message: message.into() }
}

fn query_error(project: &Project, id: &str) -> Option<QueryEditError> {
    let mut seen = HashSet::new();
    for q in &project.workspace.queries {
        if !valid_id(&q.id) {
            return Some(err(
                QueryEditErrorCode::InvalidQueryId,
                "Query IDs must be nonempty local IDs.",
            ));
        }
        if !seen.insert(q.id.as_str()) {
            return Some(err(
                QueryEditErrorCode::DuplicateQueryId,
                format!("Duplicate Query ID: {}", q.id),
            ));
        }
    }
    if !valid_id(id) {
        return Some(err(QueryEditErrorCode::InvalidQueryId, "Choose a valid local Query ID."));
    }
    None
}

fn fail_with(project: &Project, error: QueryEditError) -> QueryEditResult {
    QueryEditResult::Err(QueryEditFailure { ok: false, project: project.clone(), error })
}

fn failure(project: &Project, code: QueryEditErrorCode, message: &str) -> QueryEditResult {
    fail_with(project, err(code, message))
}

/// No-op success (input snapshot, `changed: false`).
fn unchanged(project: &Project, navigation: Option<QuerySelection>) -> QueryEditResult {
    QueryEditResult::Ok(QueryEditSuccess {
        ok: true,
        project: project.clone(),
        changed: false,
        navigation,
    })
}

fn committed(next: Project, navigation: Option<QuerySelection>) -> QueryEditResult {
    QueryEditResult::Ok(QueryEditSuccess { ok: true, project: next, changed: true, navigation })
}

fn with_queries(project: &Project, queries: Vec<QueryDef>) -> Project {
    let focus = &project.workspace.focus_query_id;
    let focus_query_id = if queries.iter().any(|q| &q.id == focus) {
        focus.clone()
    } else {
        queries.first().map(|q| q.id.clone()).unwrap_or_default()
    };
    let sources = sync_sources_from_queries(&project.sources, &queries);
    Project {
        sources,
        workspace: Workspace {
            queries,
            focus_query_id,
            key_maps: project.workspace.key_maps.clone(),
        },
        ..project.clone()
    }
}

/// Root steps may stand first in a Query (everything else needs a preceding input).
pub fn is_query_root(step: &TransformationStep) -> bool {
    matches!(
        step,
        TransformationStep::LoadCsv { .. }
            | TransformationStep::LoadParquet { .. }
            | TransformationStep::LoadPostgres { .. }
            | TransformationStep::LoadDuckdb { .. }
            | TransformationStep::FromQuery { .. }
            | TransformationStep::SqlModel { .. }
    )
}

fn local_target_id(target: &ObjectTarget) -> Option<&str> {
    match target {
        ObjectTarget::Local(id) => Some(id),
        ObjectTarget::External { .. } => None,
    }
}

/// Direct authoring upstream ids of a Query, deduplicated, in step order (`directUpstreamQueryIds`).
fn direct_upstream_ids(query: &QueryDef, ws: &Workspace) -> Vec<String> {
    let mut seen = HashSet::new();
    query
        .steps
        .iter()
        .flat_map(|step| step_dependencies(step, ws, true))
        .filter(|id| !id.is_empty() && seen.insert(id.clone()))
        .collect()
}

/// Durable owners must be rebound explicitly, never deleted as collateral.
fn protected_input_owner(project: &Project, query_id: &str) -> Option<String> {
    let ws = &project.workspace;
    let graph = project_graph_with_roots(ws, true, &[query_id.to_owned()], &[]);
    let mut affected: HashSet<&str> =
        graph.reverse_closures.get(query_id).into_iter().flatten().map(String::as_str).collect();
    affected.insert(query_id);
    for map in &ws.key_maps {
        if let KeyMapStorage::Query { query_id: qid } = &map.storage {
            if affected.contains(qid.trim()) {
                return Some(format!(
                    "Mapping \"{}\" needs this Query. Rebind or remove the Mapping first.",
                    map.name
                ));
            }
        }
    }
    for check in &project.mapping_checks {
        let host = match &check.projection {
            MappingCheckProjection::Attrs { host_query_id, .. } => host_query_id.as_str(),
            MappingCheckProjection::LabV1 => QUALITY_JOIN,
        };
        if check.input_refs.iter().map(String::as_str).chain([host]).any(|id| affected.contains(id)) {
            return Some(format!(
                "Mapping Check \"{}\" needs this Query. Rebind or remove the check first.",
                check.name
            ));
        }
    }
    None
}

// -- step scrubbing (withoutInput) ------------------------------------------

enum Without {
    Keep,
    Remove,
    Replace(TransformationStep),
}

/// Shared removal rule for inspection and mutation. Query deletion (`kind = None`) only scrubs Join/Append.
fn without_input(step: &TransformationStep, key: &str, kind: Option<QueryEdgeKind>) -> Without {
    use QueryEdgeKind as K;
    match step {
        TransformationStep::Join { right_query_id, .. }
            if matches!(kind, None | Some(K::Join)) && target_key(right_query_id) == key =>
        {
            Without::Remove
        }
        TransformationStep::FromQuery { query_id }
            if kind == Some(K::From) && target_key(query_id) == key =>
        {
            Without::Remove
        }
        TransformationStep::Append { other_query_ids } if matches!(kind, None | Some(K::Append)) => {
            let ids: Vec<ObjectTarget> =
                other_query_ids.iter().filter(|id| target_key(id) != key).cloned().collect();
            if ids.len() == other_query_ids.len() {
                Without::Keep
            } else if ids.is_empty() {
                Without::Remove
            } else {
                Without::Replace(TransformationStep::Append { other_query_ids: ids })
            }
        }
        _ => Without::Keep,
    }
}

struct Scrubbed {
    steps: Vec<TransformationStep>,
    /// Old step index → new index, only for steps retained *unmodified* (TS identity semantics).
    retained: Vec<Option<usize>>,
    changed: bool,
}

fn scrub_steps(
    steps: &[TransformationStep],
    key: &str,
    kind: Option<QueryEdgeKind>,
    only_index: Option<usize>,
) -> Scrubbed {
    let mut out = Vec::with_capacity(steps.len());
    let mut retained = Vec::with_capacity(steps.len());
    let mut changed = false;
    for (i, step) in steps.iter().enumerate() {
        let edit = if only_index.is_some_and(|only| only != i) {
            Without::Keep
        } else {
            without_input(step, key, kind)
        };
        match edit {
            Without::Keep => {
                retained.push(Some(out.len()));
                out.push(step.clone());
            }
            Without::Remove => {
                retained.push(None);
                changed = true;
            }
            Without::Replace(next) => {
                retained.push(None);
                out.push(next);
                changed = true;
            }
        }
    }
    Scrubbed { steps: out, retained, changed }
}

fn selection_after_steps(
    query_id: &str,
    retained: &[Option<usize>],
    after_len: usize,
    selection: Option<&QuerySelection>,
) -> Option<QuerySelection> {
    let sel = selection?;
    if sel.query_id.as_deref() != Some(query_id) {
        return None;
    }
    let old = sel.step_index?;
    let kept = retained.get(old).copied().flatten();
    let step_index = match kept {
        Some(i) => Some(i),
        None if after_len > 0 => Some(old.min(after_len - 1)),
        None => None,
    };
    Some(QuerySelection { query_id: Some(query_id.to_owned()), step_index })
}

// -- identity & source sync (pipeline.ts) -----------------------------------

/// Slug fragment from a human name / filename (stable, readable ids).
pub fn slugify(name: &str, max_len: usize) -> String {
    let trimmed = name.trim();
    // Strip one trailing `.ext` (ASCII alnum).
    let base = match trimmed.rfind('.') {
        Some(dot)
            if dot + 1 < trimmed.len()
                && trimmed[dot + 1..].chars().all(|c| c.is_ascii_alphanumeric()) =>
        {
            &trimmed[..dot]
        }
        _ => trimmed,
    };
    let mut slug = String::new();
    let mut in_run = false;
    for c in base.to_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            slug.push(c);
            in_run = false;
        } else if !in_run {
            slug.push('_');
            in_run = true;
        }
    }
    let slug = slug.strip_prefix('_').unwrap_or(&slug);
    let slug = slug.strip_suffix('_').unwrap_or(slug);
    let slug: String = slug.chars().take(max_len).collect();
    if slug.is_empty() { "item".into() } else { slug }
}

/// Client-proposed local id (`prefix_slug`, `prefix_slug_2`, …) unique among `existing`.
pub fn new_id<'a>(prefix: &str, name_hint: &str, existing: impl IntoIterator<Item = &'a str>) -> String {
    let taken: HashSet<&str> = existing.into_iter().collect();
    let slug = slugify(name_hint, 40);
    let mut id = format!("{prefix}_{slug}");
    let mut n = 2;
    while taken.contains(id.as_str()) {
        id = format!("{prefix}_{slug}_{n}");
        n += 1;
    }
    id
}

pub fn new_query_id<'a>(name_hint: &str, existing: impl IntoIterator<Item = &'a str>) -> String {
    new_id("q", name_hint, existing)
}

/// Last concrete path segment. Skips globs; strips a trailing `.parquet`.
fn parquet_source_name(path: &str, fallback: &str) -> String {
    let trimmed = path.trim().trim_end_matches(['/', '\\']);
    let parts: Vec<&str> = trimmed.split(['/', '\\']).filter(|p| !p.is_empty()).collect();
    for part in parts.iter().rev() {
        if part.contains('*') || part.contains('?') {
            continue;
        }
        if part.to_lowercase().ends_with(".parquet") {
            let stem = &part[..part.len() - ".parquet".len()];
            return if stem.is_empty() { fallback.to_owned() } else { stem.to_owned() };
        }
        return (*part).to_owned();
    }
    fallback.to_owned()
}

fn source_key(s: &SourceDef) -> String {
    match &s.kind {
        SourceKind::Postgres => format!(
            "pg:{}|{}.{}",
            s.connection_id
                .as_deref()
                .or(s.connection_string.as_deref())
                .unwrap_or("undefined"),
            s.schema.as_deref().unwrap_or("public"),
            s.table_name.as_deref().unwrap_or("undefined"),
        ),
        kind => format!(
            "{}:{}:{}",
            match kind {
                SourceKind::Csv => "csv",
                SourceKind::Parquet => "parquet",
                SourceKind::Duckdb => "duckdb",
                SourceKind::Postgres => unreachable!(),
            },
            s.connection_id.as_deref().unwrap_or(""),
            s.path.as_deref().unwrap_or("undefined"),
        ),
    }
}

/// Allocate `prefix_slug` / `prefix_slug_N` against a live id set (O(1) amortized).
fn alloc_source_id(prefix: &str, name_hint: &str, taken: &mut HashSet<String>) -> String {
    let slug = slugify(name_hint, 40);
    let mut id = format!("{prefix}_{slug}");
    let mut n = 2;
    while taken.contains(id.as_str()) {
        id = format!("{prefix}_{slug}_{n}");
        n += 1;
    }
    taken.insert(id.clone());
    id
}

/// Mirror Load* root steps into the Sources catalog (idempotent; `syncSourcesFromQueries`).
///
/// Near-linear in `|queries| + |sources|`: ids and keys live in HashSets. The previous
/// implementation rebuilt the full id list and HashSet on every newly inserted source
/// (O(n²) for large unsynchronized catalogs — pathological on 10k fan-in projects).
pub fn sync_sources_from_queries(sources: &[SourceDef], queries: &[QueryDef]) -> Vec<SourceDef> {
    let mut next: Vec<SourceDef> = sources.to_vec();
    let mut seen: HashSet<String> = next.iter().map(source_key).collect();
    let mut taken: HashSet<String> = next.iter().map(|s| s.id.clone()).collect();
    let existing_hive: std::collections::HashMap<String, bool> = sources
        .iter()
        .map(|s| (source_key(s), s.hive_partitioning))
        .collect();

    for q in queries {
        let Some(step) = q.steps.first() else { continue };
        match step {
            TransformationStep::LoadCsv { path, path_kind } => {
                let key = format!("csv::{path}");
                if !seen.insert(key) {
                    continue;
                }
                let file_name = path.rsplit(['/', '\\']).next().unwrap_or(&q.name).to_owned();
                next.push(SourceDef {
                    id: alloc_source_id("src", &file_name, &mut taken),
                    name: file_name,
                    kind: SourceKind::Csv,
                    path: Some(path.clone()),
                    path_kind: *path_kind,
                    connection_id: None,
                    connection_string: None,
                    schema: None,
                    table_name: None,
                    hive_partitioning: false,
                });
            }
            TransformationStep::LoadParquet { path, path_kind, connection_id } => {
                let key = format!("parquet:{}:{path}", connection_id.as_deref().unwrap_or(""));
                if !seen.insert(key.clone()) {
                    continue;
                }
                let file_name = parquet_source_name(path, &q.name);
                let hive = existing_hive.get(&key).copied().unwrap_or(false);
                next.push(SourceDef {
                    id: alloc_source_id("src", &file_name, &mut taken),
                    name: file_name,
                    kind: SourceKind::Parquet,
                    path: Some(path.clone()),
                    path_kind: *path_kind,
                    connection_id: connection_id.clone(),
                    connection_string: None,
                    schema: None,
                    table_name: None,
                    hive_partitioning: hive,
                });
            }
            TransformationStep::LoadPostgres { connection_id, connection_string, schema, table_name, .. } => {
                let schema = if schema.is_empty() { "public" } else { schema.as_str() };
                let key = format!(
                    "pg:{}|{schema}.{table_name}",
                    connection_id.as_deref().unwrap_or(connection_string)
                );
                if !seen.insert(key) {
                    continue;
                }
                let label = format!("{schema}.{table_name}");
                next.push(SourceDef {
                    id: alloc_source_id("src", &label, &mut taken),
                    name: label,
                    kind: SourceKind::Postgres,
                    path: None,
                    path_kind: FilePathKind::default(),
                    connection_id: connection_id.clone(),
                    connection_string: (!connection_string.is_empty()).then(|| connection_string.clone()),
                    schema: Some(schema.to_owned()),
                    table_name: Some(table_name.clone()),
                    hive_partitioning: false,
                });
            }
            _ => {}
        }
    }
    next
}

// ---------------------------------------------------------------------------
// Operations (operations.ts)
// ---------------------------------------------------------------------------

pub fn derive_query(project: &Project, query_id: &str) -> QueryEditResult {
    if let Some(error) = query_error(project, query_id) {
        return fail_with(project, error);
    }
    let Some(source) = project.workspace.queries.iter().find(|q| q.id == query_id) else {
        return failure(project, QueryEditErrorCode::QueryNotFound, "Source Query no longer exists.");
    };
    let used: HashSet<&str> = project.workspace.queries.iter().map(|q| q.name.as_str()).collect();
    let mut name = format!("{}_derived", source.name);
    if used.contains(name.as_str()) {
        let mut n = 2;
        while used.contains(format!("{}_{n}", source.name).as_str()) {
            n += 1;
        }
        name = format!("{}_{n}", source.name);
    }
    let id = new_query_id(&name, project.workspace.queries.iter().map(|q| q.id.as_str()));
    let query = QueryDef {
        id: id.clone(),
        name,
        steps: vec![TransformationStep::FromQuery {
            query_id: ObjectTarget::Local(source.id.clone()),
        }],
        execution: Default::default(),
    };
    let mut queries = project.workspace.queries.clone();
    queries.push(query);
    committed(
        with_queries(project, queries),
        Some(QuerySelection { query_id: Some(id), step_index: Some(0) }),
    )
}

fn removal_error(project: &Project, query_id: &str) -> Option<QueryEditError> {
    if let Some(error) = query_error(project, query_id) {
        return Some(error);
    }
    if !project.workspace.queries.iter().any(|q| q.id == query_id) {
        return None;
    }
    for query in &project.workspace.queries {
        if query.id == query_id {
            continue;
        }
        let needs_root = query.steps.iter().any(|step| {
            matches!(step, TransformationStep::FromQuery { query_id: t }
                if local_target_id(t) == Some(query_id))
        });
        let needs_sql = query.steps.iter().any(|step| match step {
            TransformationStep::SqlModel { raw_sql } | TransformationStep::CustomSql { raw_sql } => {
                crate::graph::extract_query_placeholders_pub(raw_sql).iter().any(|id| id == query_id)
            }
            _ => false,
        });
        if needs_root || needs_sql {
            return Some(err(
                QueryEditErrorCode::QueryInUse,
                format!(
                    "Query \"{}\" uses this Query {}. Rebind or remove that Query first.",
                    query.name,
                    if needs_root { "as its From input" } else { "in SQL" }
                ),
            ));
        }
    }
    protected_input_owner(project, query_id).map(|m| err(QueryEditErrorCode::QueryInUse, m))
}

/// Pure inspection; no proposed mutation is committed and hard blocks still win.
pub fn prepare_remove_query(project: &Project, query_id: &str) -> PrepareRemoveQueryResult {
    if let Some(error) = removal_error(project, query_id) {
        return PrepareRemoveQueryResult::Err(QueryEditFailure {
            ok: false,
            project: project.clone(),
            error,
        });
    }
    let mut consequences = Vec::new();
    for query in &project.workspace.queries {
        if query.id == query_id {
            continue;
        }
        for (step_index, step) in query.steps.iter().enumerate() {
            let operation = match step {
                TransformationStep::Join { .. } => RemovalOperation::Join,
                TransformationStep::Append { .. } => RemovalOperation::Append,
                _ => continue,
            };
            let action = match without_input(step, query_id, None) {
                Without::Keep => continue,
                Without::Remove => RemovalAction::RemoveStep,
                Without::Replace(_) => RemovalAction::RemoveInput,
            };
            consequences.push(QueryRemovalConsequence {
                query_id: query.id.clone(),
                query_name: query.name.clone(),
                step_index,
                operation,
                action,
            });
        }
    }
    PrepareRemoveQueryResult::Ok(PrepareRemoveQueryOk {
        ok: true,
        query_name: project
            .workspace
            .queries
            .iter()
            .find(|q| q.id == query_id)
            .map(|q| q.name.clone())
            .unwrap_or_else(|| query_id.to_owned()),
        consequences,
        revision: removal_revision(project, query_id),
    })
}

pub fn remove_query(
    project: &Project,
    query_id: &str,
    selection: Option<&QuerySelection>,
    expected_removal_revision: Option<&str>,
) -> QueryEditResult {
    if let Some(error) = removal_error(project, query_id) {
        return fail_with(project, error);
    }
    if !project.workspace.queries.iter().any(|q| q.id == query_id) {
        return unchanged(project, None);
    }
    if let Some(expected) = expected_removal_revision {
        if expected != removal_revision(project, query_id) {
            return failure(
                project,
                QueryEditErrorCode::StaleQuery,
                "Query graph changed since deletion was prepared. Review the consequences and retry.",
            );
        }
    }
    // (query id → retained map, new length) for every surviving Query whose steps changed.
    let mut touched: Vec<(String, Vec<Option<usize>>, usize)> = Vec::new();
    let mut queries = Vec::with_capacity(project.workspace.queries.len());
    for q in project.workspace.queries.iter().filter(|q| q.id != query_id) {
        let scrubbed = scrub_steps(&q.steps, query_id, None, None);
        if scrubbed.changed {
            touched.push((q.id.clone(), scrubbed.retained, scrubbed.steps.len()));
            queries.push(QueryDef { steps: scrubbed.steps, ..q.clone() });
        } else {
            queries.push(q.clone());
        }
    }
    let mut next = with_queries(project, queries.clone());
    let mut layout = project.canvas.clone().unwrap_or_else(|| CanvasLayout { positions: Default::default() });
    layout.positions.remove(query_id);
    next.canvas = Some(layout);
    if next.outputs.iter().any(|id| id == query_id) {
        next.outputs.retain(|id| id != query_id);
    }
    let navigation = match selection {
        Some(sel) if sel.query_id.as_deref() == Some(query_id) => {
            let first = queries.first();
            Some(QuerySelection {
                query_id: first.map(|q| q.id.clone()),
                step_index: first.and_then(|q| q.steps.len().checked_sub(1)),
            })
        }
        Some(sel) if sel.query_id.is_some() && sel.step_index.is_some() => touched
            .iter()
            .find(|(id, _, _)| Some(id.as_str()) == sel.query_id.as_deref())
            .and_then(|(id, retained, len)| selection_after_steps(id, retained, *len, Some(sel))),
        _ => None,
    };
    committed(next, navigation)
}

fn edit_steps(
    project: &Project,
    query_id: &str,
    edit: impl FnOnce(&QueryDef) -> QueryEditResult,
) -> QueryEditResult {
    if let Some(error) = query_error(project, query_id) {
        return fail_with(project, error);
    }
    match project.workspace.queries.iter().find(|q| q.id == query_id) {
        Some(query) => edit(query),
        None => failure(project, QueryEditErrorCode::QueryNotFound, "Query no longer exists."),
    }
}

fn commit_steps(
    project: &Project,
    query: &QueryDef,
    steps: Vec<TransformationStep>,
    navigation: Option<QuerySelection>,
) -> QueryEditResult {
    let queries = project
        .workspace
        .queries
        .iter()
        .map(|q| if q.id == query.id { QueryDef { steps: steps.clone(), ..q.clone() } } else { q.clone() })
        .collect();
    committed(with_queries(project, queries), navigation)
}

pub fn remove_edge(
    project: &Project,
    query_id: &str,
    kind: QueryEdgeKind,
    other: &ObjectTarget,
    step_index: Option<usize>,
    selection: Option<&QuerySelection>,
) -> QueryEditResult {
    edit_steps(project, query_id, |query| {
        if step_index.is_some_and(|i| i >= query.steps.len()) {
            return failure(project, QueryEditErrorCode::InvalidStepIndex, "Edge step no longer exists.");
        }
        let scrubbed = scrub_steps(&query.steps, &target_key(other), Some(kind), step_index);
        if !scrubbed.changed {
            return unchanged(project, None);
        }
        let steps = &scrubbed.steps;
        if kind == QueryEdgeKind::From && steps.first().is_some_and(|s| !is_query_root(s)) {
            return failure(
                project,
                QueryEditErrorCode::RootRequired,
                "Cannot remove FromQuery while later steps remain — delete those steps first.",
            );
        }
        if let Some(owner) = protected_input_owner(project, &query.id) {
            return fail_with(project, err(QueryEditErrorCode::QueryInUse, owner));
        }
        if steps.is_empty()
            && (project.outputs.contains(&query.id)
                || project.workspace.queries.iter().any(|q| {
                    q.id != query.id
                        && direct_upstream_ids(q, &project.workspace).iter().any(|id| *id == query.id)
                }))
        {
            return failure(
                project,
                QueryEditErrorCode::QueryInUse,
                "Other Queries or published outputs need this Query. Rebind them before clearing its input.",
            );
        }
        let navigation = selection_after_steps(&query.id, &scrubbed.retained, steps.len(), selection);
        commit_steps(project, query, scrubbed.steps, navigation)
    })
}

/// `pairsToOn`: trim, default blank right to left, drop pairs with blank left.
fn pairs_to_on(pairs: &[JoinKeyPair]) -> (Vec<String>, Vec<String>) {
    pairs
        .iter()
        .filter_map(|p| {
            let left = p.left.trim();
            let right = if p.right.trim().is_empty() { left } else { p.right.trim() };
            (!left.is_empty()).then(|| (left.to_owned(), right.to_owned()))
        })
        .unzip()
}

pub fn apply_join(
    project: &Project,
    query_id: &str,
    right: &ObjectTarget,
    pairs: &[JoinKeyPair],
    join_type: Option<JoinType>,
) -> QueryEditResult {
    if let Some(error) = query_error(project, query_id) {
        return fail_with(project, error);
    }
    let Some(host) = project.workspace.queries.iter().find(|q| q.id == query_id) else {
        return failure(project, QueryEditErrorCode::QueryNotFound, "Host Query no longer exists.");
    };
    match right {
        ObjectTarget::External { reference_id, kind, id } => {
            if *kind != ObjectKind::Query
                || id.trim().is_empty()
                || !project.references.iter().any(|r| &r.id == reference_id)
            {
                return failure(
                    project,
                    QueryEditErrorCode::InvalidReference,
                    "Referenced Query is not available in this project.",
                );
            }
        }
        ObjectTarget::Local(id) => {
            if !valid_id(id) {
                return failure(project, QueryEditErrorCode::InvalidQueryId, "Choose a valid right Query.");
            }
            if *id == host.id {
                return failure(project, QueryEditErrorCode::SelfJoin, "Cannot join a query to itself");
            }
            if !project.workspace.queries.iter().any(|q| q.id == *id) {
                return failure(project, QueryEditErrorCode::QueryNotFound, "Right Query no longer exists.");
            }
        }
    }
    // Empty ON keys are intentional editable IR, never fabricated "id" keys.
    let (left_on, right_on) = pairs_to_on(pairs);
    let step = TransformationStep::Join {
        right_query_id: right.clone(),
        join_type: join_type.unwrap_or(JoinType::Inner),
        left_on,
        right_on,
    };
    let right_key = target_key(right);
    let existing = host.steps.iter().position(|s| {
        matches!(s, TransformationStep::Join { right_query_id, .. } if target_key(right_query_id) == right_key)
    });
    let index = existing.unwrap_or(host.steps.len());
    let navigation = Some(QuerySelection { query_id: Some(host.id.clone()), step_index: Some(index) });
    if existing.is_some_and(|i| host.steps[i] == step) {
        return unchanged(project, navigation);
    }
    let mut steps = host.steps.clone();
    match existing {
        Some(i) => steps[i] = step,
        None => steps.push(step),
    }
    let queries = project
        .workspace
        .queries
        .iter()
        .map(|q| if q.id == host.id { QueryDef { steps: steps.clone(), ..q.clone() } } else { q.clone() })
        .collect();
    committed(with_queries(project, queries), navigation)
}

pub fn replace_step(
    project: &Project,
    query_id: &str,
    index: usize,
    step: TransformationStep,
) -> QueryEditResult {
    edit_steps(project, query_id, |query| {
        if index >= query.steps.len() {
            return failure(project, QueryEditErrorCode::InvalidStepIndex, "Step no longer exists.");
        }
        if query.steps[index] == step {
            return unchanged(project, None);
        }
        let mut steps = query.steps.clone();
        steps[index] = step;
        commit_steps(project, query, steps, None)
    })
}

pub fn move_step(project: &Project, query_id: &str, index: usize, direction: i8) -> QueryEditResult {
    edit_steps(project, query_id, |query| {
        if index >= query.steps.len() {
            return failure(project, QueryEditErrorCode::InvalidStepIndex, "Step no longer exists.");
        }
        let next = index as i64 + direction as i64;
        if next < 0
            || next >= query.steps.len() as i64
            || (is_query_root(&query.steps[0]) && (index == 0 || next == 0))
        {
            return unchanged(project, None);
        }
        let next = next as usize;
        let mut steps = query.steps.clone();
        steps.swap(index, next);
        commit_steps(
            project,
            query,
            steps,
            Some(QuerySelection { query_id: Some(query.id.clone()), step_index: Some(next) }),
        )
    })
}

pub fn append_step(project: &Project, query_id: &str, step: TransformationStep) -> QueryEditResult {
    edit_steps(project, query_id, |query| {
        let at = query.steps.len();
        let mut steps = query.steps.clone();
        steps.push(step);
        commit_steps(
            project,
            query,
            steps,
            Some(QuerySelection { query_id: Some(query.id.clone()), step_index: Some(at) }),
        )
    })
}

pub fn remove_step(
    project: &Project,
    query_id: &str,
    index: usize,
    selected_index: Option<usize>,
) -> QueryEditResult {
    edit_steps(project, query_id, |query| {
        if index >= query.steps.len() {
            return failure(project, QueryEditErrorCode::InvalidStepIndex, "Step no longer exists.");
        }
        if is_query_root(&query.steps[index]) && query.steps.len() > 1 {
            return failure(
                project,
                QueryEditErrorCode::RootRequired,
                "Remove later steps first, or clear the query — root step is required.",
            );
        }
        let mut steps = query.steps.clone();
        steps.remove(index);
        let next_index = match selected_index {
            Some(sel) if !steps.is_empty() => {
                let adjusted = if sel >= index { sel.saturating_sub(1) } else { sel };
                Some(adjusted.min(steps.len() - 1))
            }
            _ => None,
        };
        commit_steps(
            project,
            query,
            steps,
            Some(QuerySelection { query_id: Some(query.id.clone()), step_index: next_index }),
        )
    })
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn project(queries: serde_json::Value) -> Project {
        serde_json::from_value(json!({
            "format_version": 6,
            "id": "p1",
            "name": "P",
            "project_uid": "uid-1",
            "workspace": { "queries": queries, "focus_query_id": "orders", "key_maps": [] },
        }))
        .expect("project")
    }

    fn csv(id: &str, name: &str) -> serde_json::Value {
        json!({ "id": id, "name": name, "steps": [
            { "type": "LoadCsv", "payload": { "path": format!("/data/{id}.csv") } }
        ] })
    }

    fn base() -> Project {
        project(json!([
            csv("orders", "Orders"),
            csv("customers", "Customers"),
            { "id": "report", "name": "Report", "steps": [
                { "type": "FromQuery", "payload": { "query_id": "orders" } },
                { "type": "Join", "payload": { "right_query_id": "customers",
                    "join_type": "inner", "left_on": ["cid"], "right_on": ["id"] } },
                { "type": "Append", "payload": { "other_query_ids": ["customers", "orders"] } },
            ] },
        ]))
    }

    fn query<'a>(p: &'a Project, id: &str) -> &'a QueryDef {
        p.workspace.queries.iter().find(|q| q.id == id).unwrap()
    }

    fn edit(args: QueryEditArgs) -> QueryEditResult {
        match query_edit(args) {
            QueryEditResponse::Edit(r) => r,
            other => panic!("expected edit response, got {other:?}"),
        }
    }

    #[test]
    fn derive_query_allocates_name_id_and_navigation() {
        let p = base();
        let r = derive_query(&p, "orders");
        assert!(r.is_ok() && r.changed());
        let next = r.project();
        let derived = query(next, "q_orders_derived");
        assert_eq!(derived.name, "Orders_derived");
        assert_eq!(
            derived.steps,
            vec![TransformationStep::FromQuery { query_id: "orders".into() }]
        );
        assert_eq!(
            r.navigation(),
            Some(&QuerySelection { query_id: Some("q_orders_derived".into()), step_index: Some(0) })
        );
        assert_eq!(next.workspace.focus_query_id, "orders");
        // Deriving again picks a numbered name and a fresh id.
        let r2 = derive_query(next, "orders");
        assert!(query(r2.project(), "q_orders_2").name == "Orders_2");
        assert_eq!(derive_query(&p, "nope").error().unwrap().code, QueryEditErrorCode::QueryNotFound);
    }

    #[test]
    fn derive_query_preserves_key_maps_and_identity() {
        let mut p = base();
        let mut km = crate::model::KeyMapDef::new("map_keep", "Keep");
        km.entries.push(crate::model::KeyMapEntry::pair("a", "b"));
        p.workspace.key_maps = vec![km.clone()];
        let before_maps = p.workspace.key_maps.clone();
        let r = derive_query(&p, "orders");
        assert!(r.is_ok());
        assert_eq!(r.project().workspace.key_maps, before_maps);
        let derived_id = r.navigation().unwrap().query_id.clone().unwrap();
        assert_ne!(derived_id, "orders");
        assert!(r.project().workspace.queries.iter().any(|q| q.id == derived_id));
    }

    #[test]
    fn derive_query_mirrors_load_steps_into_sources() {
        let p = base();
        let next = derive_query(&p, "orders");
        // Load roots of the original queries are synced into the catalog.
        let names: Vec<_> = next.project().sources.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, vec!["orders.csv", "customers.csv"]);
        assert_eq!(next.project().sources[0].id, "src_orders");
    }

    #[test]
    fn apply_join_allows_empty_keys_and_updates_in_place() {
        let p = project(json!([csv("a", "A"), csv("b", "B")]));
        let r = apply_join(&p, "a", &"b".into(), &[], None);
        assert!(r.is_ok() && r.changed());
        let join = &query(r.project(), "a").steps[1];
        assert_eq!(
            join,
            &TransformationStep::Join {
                right_query_id: "b".into(),
                join_type: JoinType::Inner,
                left_on: vec![],
                right_on: vec![],
            }
        );
        assert_eq!(r.navigation().unwrap().step_index, Some(1));

        // Same join again → no change, navigation still points at it.
        let again = apply_join(r.project(), "a", &"b".into(), &[], None);
        assert!(again.is_ok() && !again.changed());
        assert_eq!(again.navigation().unwrap().step_index, Some(1));

        // Pairs: blank right defaults to left, blank-left pairs are dropped; replaces in place.
        let pairs = [
            JoinKeyPair { left: " id ".into(), right: "".into() },
            JoinKeyPair { left: "".into(), right: "ignored".into() },
            JoinKeyPair { left: "k".into(), right: "k2".into() },
        ];
        let r2 = apply_join(r.project(), "a", &"b".into(), &pairs, Some(JoinType::Left));
        assert!(r2.changed());
        let a = query(r2.project(), "a");
        assert_eq!(a.steps.len(), 2);
        assert_eq!(
            a.steps[1],
            TransformationStep::Join {
                right_query_id: "b".into(),
                join_type: JoinType::Left,
                left_on: vec!["id".into(), "k".into()],
                right_on: vec!["id".into(), "k2".into()],
            }
        );
    }

    #[test]
    fn apply_join_refusals() {
        let p = project(json!([csv("a", "A"), csv("b", "B")]));
        assert_eq!(
            apply_join(&p, "a", &"a".into(), &[], None).error().unwrap().code,
            QueryEditErrorCode::SelfJoin
        );
        assert_eq!(
            apply_join(&p, "a", &"zzz".into(), &[], None).error().unwrap().code,
            QueryEditErrorCode::QueryNotFound
        );
        assert_eq!(
            apply_join(&p, "a", &"xref:r:query:x".into(), &[], None).error().unwrap().code,
            QueryEditErrorCode::InvalidQueryId
        );
        assert_eq!(
            apply_join(&p, "nope", &"b".into(), &[], None).error().unwrap().code,
            QueryEditErrorCode::QueryNotFound
        );
        let ext = ObjectTarget::external("r1", ObjectKind::Query, "x");
        assert_eq!(
            apply_join(&p, "a", &ext, &[], None).error().unwrap().code,
            QueryEditErrorCode::InvalidReference
        );
    }

    #[test]
    fn self_join_refused_through_host_entry_even_with_stale_revision() {
        let p = project(json!([csv("a", "A")]));
        let r = edit(QueryEditArgs {
            project: p,
            expected_revision: Some("not-the-revision".into()),
            op: QueryEditOp::ApplyJoin {
                query_id: "a".into(),
                right: "a".into(),
                pairs: vec![],
                join_type: None,
            },
        });
        // Domain validation wins over staleness.
        assert_eq!(r.error().unwrap().code, QueryEditErrorCode::SelfJoin);
    }

    #[test]
    fn prepare_remove_lists_consequences_and_remove_scrubs_inputs() {
        let p = base();
        let PrepareRemoveQueryResult::Ok(prep) = prepare_remove_query(&p, "customers") else {
            panic!("expected ok")
        };
        assert_eq!(prep.query_name, "Customers");
        assert_eq!(
            prep.consequences,
            vec![
                QueryRemovalConsequence {
                    query_id: "report".into(),
                    query_name: "Report".into(),
                    step_index: 1,
                    operation: RemovalOperation::Join,
                    action: RemovalAction::RemoveStep,
                },
                QueryRemovalConsequence {
                    query_id: "report".into(),
                    query_name: "Report".into(),
                    step_index: 2,
                    operation: RemovalOperation::Append,
                    action: RemovalAction::RemoveInput,
                },
            ]
        );
        let sel = QuerySelection { query_id: Some("report".into()), step_index: Some(2) };
        let r = remove_query(&p, "customers", Some(&sel), Some(&prep.revision));
        assert!(r.is_ok() && r.changed());
        let report = query(r.project(), "report");
        assert_eq!(report.steps.len(), 2);
        assert_eq!(
            report.steps[1],
            TransformationStep::Append { other_query_ids: vec!["orders".into()] }
        );
        assert!(r.project().workspace.queries.iter().all(|q| q.id != "customers"));
        // Selected Append was rewritten (not retained): clamp into range.
        assert_eq!(r.navigation().unwrap().step_index, Some(1));
        assert!(r.project().canvas.is_some());

        // Removing the selected Query navigates to the first remaining Query's last step.
        let sel_self = QuerySelection { query_id: Some("customers".into()), step_index: Some(0) };
        let r2 = remove_query(&p, "customers", Some(&sel_self), None);
        assert_eq!(
            r2.navigation(),
            Some(&QuerySelection { query_id: Some("orders".into()), step_index: Some(0) })
        );
        // Missing Query is a no-op success.
        let r3 = remove_query(&p, "ghost", None, Some("anything"));
        assert!(r3.is_ok() && !r3.changed());
    }

    #[test]
    fn remove_query_blocked_by_from_input_sql_and_stale_revision() {
        let p = base();
        // `report` starts FromQuery(orders): orders cannot be removed.
        let e = prepare_remove_query(&p, "orders");
        let PrepareRemoveQueryResult::Err(f) = e else { panic!("expected refusal") };
        assert_eq!(f.error.code, QueryEditErrorCode::QueryInUse);
        assert!(f.error.message.contains("as its From input"));

        let sql = project(json!([csv("a", "A"), { "id": "m", "name": "M", "steps": [
            { "type": "SqlModel", "payload": { "raw_sql": "select * from {{query: a }}" } } ] }]));
        let r = remove_query(&sql, "a", None, None);
        assert_eq!(r.error().unwrap().code, QueryEditErrorCode::QueryInUse);
        assert!(r.error().unwrap().message.contains("in SQL"));

        // CustomSql cites are protected the same way as SqlModel.
        let custom = project(json!([csv("a", "A"), { "id": "m", "name": "M", "steps": [
            { "type": "CustomSql", "payload": { "raw_sql": "select * from {{query:a}}" } } ] }]));
        let r = remove_query(&custom, "a", None, None);
        assert_eq!(r.error().unwrap().code, QueryEditErrorCode::QueryInUse);
        assert!(r.error().unwrap().message.contains("in SQL"));

        // Stale deletion token after the graph changed.
        let PrepareRemoveQueryResult::Ok(prep) = prepare_remove_query(&p, "customers") else {
            panic!()
        };
        let changed = append_step(&p, "customers", TransformationStep::Limit { n: 1 });
        let stale = remove_query(changed.project(), "customers", None, Some(&prep.revision));
        assert_eq!(stale.error().unwrap().code, QueryEditErrorCode::StaleQuery);
    }

    #[test]
    fn remove_query_protected_by_mapping_and_check() {
        let mut p = base();
        // Query-backed KeyMap bound to `customers`.
        p.workspace.key_maps.push(serde_json::from_value(json!({
            "id": "km", "name": "Cust map", "storage": { "kind": "query", "query_id": "customers" }
        })).unwrap());
        let e = prepare_remove_query(&p, "customers");
        let PrepareRemoveQueryResult::Err(f) = e else { panic!("expected refusal") };
        assert_eq!(f.error.code, QueryEditErrorCode::QueryInUse);
        assert_eq!(
            f.error.message,
            "Mapping \"Cust map\" needs this Query. Rebind or remove the Mapping first."
        );
        // Downstream consumers are protected too: `report` joins `customers`, but the map's
        // query is `customers`; removing `orders` is blocked earlier by the From input.
        // A Mapping bound to a downstream Query also blocks removing its upstream edge.
        p.workspace.key_maps[0].storage = KeyMapStorage::Query { query_id: "report".into() };
        let r = remove_edge(&p, "report", QueryEdgeKind::Join, &"customers".into(), None, None);
        assert_eq!(r.error().unwrap().code, QueryEditErrorCode::QueryInUse);

        // Mapping Check on a Help-Lab projection hosts on `quality_joined`.
        let mut c = base();
        c.workspace.queries.push(serde_json::from_value(csv(QUALITY_JOIN, "Q")).unwrap());
        c.mapping_checks.push(serde_json::from_value(json!({
            "id": "chk", "name": "Check", "map_id": "km", "input_refs": [],
            "projection": { "kind": "lab_v1" }
        })).unwrap());
        let PrepareRemoveQueryResult::Err(f) = prepare_remove_query(&c, QUALITY_JOIN) else {
            panic!("expected refusal")
        };
        assert!(f.error.message.starts_with("Mapping Check \"Check\""));
    }

    #[test]
    fn remove_query_scrubs_outputs_canvas_and_ignores_seed_mapping_provenance() {
        let mut p = base();
        p.outputs = vec!["customers".into(), "orders".into()];
        p.canvas = Some(CanvasLayout {
            positions: [
                ("customers".into(), crate::CanvasPosition { x: 1.0, y: 2.0 }),
                ("orders".into(), crate::CanvasPosition { x: 3.0, y: 4.0 }),
            ]
            .into_iter()
            .collect(),
        });
        // Seed authoring_context is provenance only — not a live binding that blocks delete.
        p.workspace.key_maps.push(serde_json::from_value(json!({
            "id": "seed",
            "name": "Seed",
            "storage": { "kind": "seed" },
            "from_columns": ["from"],
            "output_columns": ["to"],
            "authoring_context": {
                "source_query_id": "customers",
                "source_columns": ["id"],
                "target_query_id": "orders",
                "target_columns": ["cid"]
            }
        })).unwrap());
        let before_maps = p.workspace.key_maps.clone();
        let r = remove_query(&p, "customers", None, None);
        assert!(r.is_ok() && r.changed());
        assert_eq!(r.project().outputs, vec!["orders".to_string()]);
        let canvas = r.project().canvas.as_ref().unwrap();
        assert!(!canvas.positions.contains_key("customers"));
        assert!(canvas.positions.contains_key("orders"));
        assert_eq!(r.project().workspace.key_maps, before_maps);
    }

    #[test]
    fn revision_op_returns_target_token_or_null() {
        let p = base();
        let expected = query_revision(&p, "orders");
        assert!(expected.is_some());
        let got = query_edit(QueryEditArgs {
            project: p.clone(),
            expected_revision: None,
            op: QueryEditOp::Revision { query_id: "orders".into() },
        });
        assert_eq!(got, QueryEditResponse::Revision { revision: expected });
        let missing = query_edit(QueryEditArgs {
            project: p,
            expected_revision: None,
            op: QueryEditOp::Revision { query_id: "ghost".into() },
        });
        assert_eq!(missing, QueryEditResponse::Revision { revision: None });
    }

    #[test]
    fn expected_revision_staleness_is_rejected() {
        let p = base();
        let rev = query_revision(&p, "orders").expect("revision");
        let step = TransformationStep::Limit { n: 5 };
        let ok = edit(QueryEditArgs {
            project: p.clone(),
            expected_revision: Some(rev.clone()),
            op: QueryEditOp::AppendStep { query_id: "orders".into(), step: step.clone() },
        });
        assert!(ok.is_ok() && ok.changed());
        // The edit changes the target; replaying the old token against the new snapshot is stale.
        let stale = edit(QueryEditArgs {
            project: ok.project().clone(),
            expected_revision: Some(rev),
            op: QueryEditOp::AppendStep { query_id: "orders".into(), step },
        });
        let error = stale.error().unwrap();
        assert_eq!(error.code, QueryEditErrorCode::StaleQuery);
        assert!(!stale.changed());
        // Unknown query ⇒ no revision ⇒ stale when one is claimed (no-op success path).
        let missing = edit(QueryEditArgs {
            project: p,
            expected_revision: Some("x".into()),
            op: QueryEditOp::RemoveQuery {
                query_id: "ghost".into(),
                selection: None,
                expected_removal_revision: None,
            },
        });
        assert_eq!(missing.error().unwrap().code, QueryEditErrorCode::StaleQuery);
    }

    #[test]
    fn root_required_when_removing_root_with_later_steps() {
        let p = base();
        let r = remove_step(&p, "report", 0, None);
        assert_eq!(r.error().unwrap().code, QueryEditErrorCode::RootRequired);
        let e = remove_edge(&p, "report", QueryEdgeKind::From, &"orders".into(), None, None);
        assert_eq!(e.error().unwrap().code, QueryEditErrorCode::RootRequired);
        // A single-step query may clear its own root.
        let only = project(json!([csv("a", "A"), csv("b", "B")]));
        let cleared = remove_step(&only, "b", 0, Some(0));
        assert!(cleared.changed());
        assert!(query(cleared.project(), "b").steps.is_empty());
        assert_eq!(cleared.navigation().unwrap().step_index, None);
        // Other steps can go; selection shifts down.
        let r2 = remove_step(&p, "report", 1, Some(2));
        assert_eq!(query(r2.project(), "report").steps.len(), 2);
        assert_eq!(r2.navigation().unwrap().step_index, Some(1));
    }

    #[test]
    fn root_required_for_sql_model_and_all_load_variants() {
        assert!(is_query_root(&TransformationStep::SqlModel {
            raw_sql: "select 1".into()
        }));
        assert!(is_query_root(&TransformationStep::LoadParquet {
            path: "x.parquet".into(),
            path_kind: Default::default(),
            connection_id: None,
        }));
        assert!(is_query_root(&TransformationStep::LoadPostgres {
            connection_id: Some("c".into()),
            connection_string: String::new(),
            schema: "public".into(),
            table_name: "t".into(),
            source_alias: None,
        }));
        assert!(is_query_root(&TransformationStep::LoadDuckdb {
            connection_id: None,
            path: "x.duckdb".into(),
            path_kind: Default::default(),
            schema: "main".into(),
            table_name: "t".into(),
            source_alias: None,
        }));
        assert!(is_query_root(&TransformationStep::FromQuery {
            query_id: "orders".into()
        }));
        assert!(is_query_root(&TransformationStep::LoadCsv {
            path: "x.csv".into(),
            path_kind: Default::default(),
        }));
        // SqlModel root cannot be removed or swapped below Limit.
        let p = project(json!([csv("orders", "Orders"), {
            "id": "sqlq", "name": "SqlQ",
            "steps": [
                { "type": "SqlModel", "payload": { "raw_sql": "select 1 as x" } },
                { "type": "Limit", "payload": { "n": 1 } }
            ]
        }]));
        assert_eq!(
            remove_step(&p, "sqlq", 0, None).error().unwrap().code,
            QueryEditErrorCode::RootRequired
        );
        // Moving Limit onto the root slot is a no-op (root slot protected).
        let moved = move_step(&p, "sqlq", 1, -1);
        assert!(moved.is_ok() && !moved.changed());
        assert_eq!(query(moved.project(), "sqlq").steps.len(), 2);
        assert!(matches!(
            query(moved.project(), "sqlq").steps[0],
            TransformationStep::SqlModel { .. }
        ));
    }

    #[test]
    fn remove_edge_clearing_input_needs_no_consumers() {
        let p = project(json!([csv("a", "A"), { "id": "d", "name": "D", "steps": [
            { "type": "FromQuery", "payload": { "query_id": "a" } } ] },
            { "id": "e", "name": "E", "steps": [
            { "type": "FromQuery", "payload": { "query_id": "d" } } ] }]));
        let r = remove_edge(&p, "d", QueryEdgeKind::From, &"a".into(), Some(0), None);
        assert_eq!(r.error().unwrap().code, QueryEditErrorCode::QueryInUse);
        let ok = remove_edge(&p, "e", QueryEdgeKind::From, &"d".into(), None, None);
        assert!(ok.changed());
        assert!(query(ok.project(), "e").steps.is_empty());
        let bad_idx = remove_edge(&p, "d", QueryEdgeKind::From, &"a".into(), Some(9), None);
        assert_eq!(bad_idx.error().unwrap().code, QueryEditErrorCode::InvalidStepIndex);
        // Nothing to remove → no-op success.
        let noop = remove_edge(&p, "d", QueryEdgeKind::Join, &"a".into(), None, None);
        assert!(noop.is_ok() && !noop.changed());
    }

    #[test]
    fn remove_edge_duplicate_join_honors_step_index_without_fallback() {
        let p = project(json!([
            csv("left", "L"), csv("right", "R"),
            { "id": "host", "name": "Host", "steps": [
                { "type": "FromQuery", "payload": { "query_id": "left" } },
                { "type": "Join", "payload": { "right_query_id": "right", "join_type": "inner",
                    "left_on": ["a"], "right_on": ["a"] } },
                { "type": "Join", "payload": { "right_query_id": "right", "join_type": "left",
                    "left_on": ["b"], "right_on": ["b"] } },
            ] },
        ]));
        // Stale index must refuse — never fall back to another Join to the same right.
        let stale = remove_edge(&p, "host", QueryEdgeKind::Join, &"right".into(), Some(9), None);
        assert_eq!(stale.error().unwrap().code, QueryEditErrorCode::InvalidStepIndex);
        assert_eq!(query(&p, "host").steps.len(), 3);

        let only_second = remove_edge(&p, "host", QueryEdgeKind::Join, &"right".into(), Some(2), None);
        assert!(only_second.changed());
        let steps = &query(only_second.project(), "host").steps;
        assert_eq!(steps.len(), 2);
        let TransformationStep::Join { join_type, left_on, .. } = &steps[1] else { panic!() };
        assert_eq!(*join_type, JoinType::Inner);
        assert_eq!(left_on, &vec!["a".to_string()]);
    }

    #[test]
    fn remove_query_blocked_by_attrs_check_and_input_refs() {
        let mut p = base();
        // Free leaf cited only by the Check — not by Join/From graph edges.
        p.workspace.queries.push(serde_json::from_value(csv("extra", "Extra")).unwrap());
        p.mapping_checks.push(serde_json::from_value(json!({
            "id": "chk_attrs", "name": "Attrs check", "map_id": "km",
            "input_refs": ["extra"],
            "projection": {
                "kind": "attrs",
                "host_query_id": "report",
                "left_attr": "a", "right_attr": "b", "sample_column": "a"
            }
        })).unwrap());
        let PrepareRemoveQueryResult::Err(f) = prepare_remove_query(&p, "extra") else {
            panic!("input_refs must protect extra")
        };
        assert_eq!(f.error.code, QueryEditErrorCode::QueryInUse);
        assert!(
            f.error.message.contains("Attrs check"),
            "got {}",
            f.error.message
        );

        let PrepareRemoveQueryResult::Err(f2) = prepare_remove_query(&p, "report") else {
            panic!("Attrs host_query_id must protect report")
        };
        assert_eq!(f2.error.code, QueryEditErrorCode::QueryInUse);
        assert!(f2.error.message.contains("Attrs check"), "got {}", f2.error.message);
    }

    #[test]
    fn prepare_remove_stales_when_new_consumer_appears() {
        let p = base();
        let PrepareRemoveQueryResult::Ok(prep) = prepare_remove_query(&p, "customers") else {
            panic!("expected ok prepare")
        };
        // New consumer without editing the deletion target still changes the removal token.
        let with_consumer = append_step(
            &p,
            "orders",
            TransformationStep::Join {
                right_query_id: "customers".into(),
                join_type: JoinType::Inner,
                left_on: vec!["cid".into()],
                right_on: vec!["id".into()],
            },
        );
        assert!(with_consumer.changed());
        let stale = remove_query(
            with_consumer.project(),
            "customers",
            None,
            Some(&prep.revision),
        );
        assert_eq!(stale.error().unwrap().code, QueryEditErrorCode::StaleQuery);
    }

    #[test]
    fn apply_join_to_registered_external_reference_appends_distinct_join() {
        let mut p = project(json!([csv("a", "A")]));
        p.references.push(serde_json::from_value(json!({
            "id": "r1",
            "alias": "Other",
            "locator": "../other.dwhq.json",
            "expected_project_uid": "uid-other",
            "locked_revision": "hash"
        })).unwrap());
        let ext = ObjectTarget::external("r1", ObjectKind::Query, "foreign_q");
        let first = apply_join(&p, "a", &ext, &[], Some(JoinType::Left));
        assert!(first.changed());
        assert_eq!(query(first.project(), "a").steps.len(), 2);
        let second = apply_join(
            first.project(),
            "a",
            &ObjectTarget::external("r1", ObjectKind::Query, "other_q"),
            &[],
            Some(JoinType::Inner),
        );
        assert!(second.changed());
        let steps = &query(second.project(), "a").steps;
        assert_eq!(steps.len(), 3, "distinct external object ids append separate Joins");
        assert!(matches!(
            &steps[1],
            TransformationStep::Join { right_query_id: ObjectTarget::External { id, .. }, .. }
                if id == "foreign_q"
        ));
        assert!(matches!(
            &steps[2],
            TransformationStep::Join { right_query_id: ObjectTarget::External { id, .. }, .. }
                if id == "other_q"
        ));
    }

    #[test]
    fn move_replace_append_step_semantics() {
        let p = base();
        // Root stays pinned.
        assert!(!move_step(&p, "report", 1, -1).changed());
        let moved = move_step(&p, "report", 1, 1);
        assert!(moved.changed());
        assert!(matches!(query(moved.project(), "report").steps[2], TransformationStep::Join { .. }));
        assert_eq!(moved.navigation().unwrap().step_index, Some(2));
        assert!(!move_step(&p, "report", 2, 1).changed());
        assert_eq!(
            move_step(&p, "report", 9, 1).error().unwrap().code,
            QueryEditErrorCode::InvalidStepIndex
        );
        let same = replace_step(&p, "report", 0, query(&p, "report").steps[0].clone());
        assert!(same.is_ok() && !same.changed());
        let rep = replace_step(&p, "report", 2, TransformationStep::Limit { n: 3 });
        assert!(rep.changed());
        let app = append_step(&p, "report", TransformationStep::Limit { n: 3 });
        assert_eq!(app.navigation().unwrap().step_index, Some(3));
    }

    #[test]
    fn invalid_or_duplicate_ids_block_every_edit() {
        let dup = project(json!([csv("a", "A"), csv("a", "A2")]));
        assert_eq!(
            derive_query(&dup, "a").error().unwrap().code,
            QueryEditErrorCode::DuplicateQueryId
        );
        let bad = project(json!([csv(" a", "A")]));
        assert_eq!(
            append_step(&bad, "a", TransformationStep::Limit { n: 1 }).error().unwrap().code,
            QueryEditErrorCode::InvalidQueryId
        );
        assert_eq!(query_revision(&dup, "a"), None);
    }

    #[test]
    fn slug_and_id_allocation_match_typescript() {
        assert_eq!(slugify("Orders.CSV", 40), "orders");
        assert_eq!(slugify("  Hello, World!  ", 40), "hello_world");
        assert_eq!(slugify("___", 40), "item");
        assert_eq!(slugify("", 40), "item");
        assert_eq!(new_query_id("Orders", ["q_orders", "q_orders_2"]), "q_orders_3");
        assert_eq!(parquet_source_name("s3://b/data/part-*.parquet", "x"), "data");
        assert_eq!(parquet_source_name("/tmp/a/Sales.PARQUET/", "x"), "Sales");
    }

    #[test]
    fn wire_shapes_round_trip_camel_case() {
        let args: QueryEditArgs = serde_json::from_value(json!({
            "project": serde_json::to_value(base()).unwrap(),
            "expectedRevision": query_revision(&base(), "orders"),
            "op": { "op": "applyJoin", "queryId": "orders", "right": "customers",
                    "pairs": [{ "left": "id", "right": "id" }], "joinType": "left" },
        }))
        .unwrap();
        assert!(matches!(args.op, QueryEditOp::ApplyJoin { join_type: Some(JoinType::Left), .. }));
        let resp = serde_json::to_value(query_edit(args)).unwrap();
        assert_eq!(resp["kind"], "edit");
        assert_eq!(resp["ok"], true);
        assert_eq!(resp["changed"], true);
        assert_eq!(resp["navigation"]["stepIndex"], 1);
        let prep = serde_json::to_value(query_edit(QueryEditArgs {
            project: base(),
            expected_revision: None,
            op: QueryEditOp::PrepareRemove { query_id: "customers".into() },
        }))
        .unwrap();
        assert_eq!(prep["kind"], "prepareRemove");
        assert_eq!(prep["consequences"][0]["action"], "remove_step");
        assert_eq!(prep["consequences"][0]["operation"], "Join");
        let fail = serde_json::to_value(edit(QueryEditArgs {
            project: base(),
            expected_revision: None,
            op: QueryEditOp::RemoveStep { query_id: "report".into(), index: 0, selected_index: None },
        }))
        .unwrap();
        assert_eq!(fail["ok"], false);
        assert_eq!(fail["error"]["code"], "root_required");
    }

    #[test]
    fn unrelated_empty_append_is_not_a_deletion_consequence() {
        // Append that does not reference the deleted query must stay out of consequences
        // even when it is empty / draft-shaped.
        let mut p = base();
        let report = p.workspace.queries.iter_mut().find(|q| q.id == "report").unwrap();
        report.steps.push(TransformationStep::Append {
            other_query_ids: vec![],
        });
        let PrepareRemoveQueryResult::Ok(prep) = prepare_remove_query(&p, "customers") else {
            panic!("expected ok")
        };
        assert!(
            prep.consequences
                .iter()
                .all(|c| !(c.operation == RemovalOperation::Append && c.action == RemovalAction::RemoveStep && c.step_index == 3)),
            "empty Append unrelated to customers must not be listed: {:?}",
            prep.consequences
        );
        let r = remove_query(&p, "customers", None, Some(&prep.revision));
        assert!(r.is_ok() && r.changed());
        let report = query(r.project(), "report");
        assert!(
            matches!(report.steps.last(), Some(TransformationStep::Append { other_query_ids }) if other_query_ids.is_empty()),
            "unrelated empty Append must survive deletion"
        );
    }

    #[test]
    fn empty_project_after_last_query_delete_repairs_focus_and_navigation() {
        let mut p = project(json!([csv("only", "Only")]));
        p.workspace.focus_query_id = "only".into();
        let sel = QuerySelection {
            query_id: Some("only".into()),
            step_index: Some(0),
        };
        let r = remove_query(&p, "only", Some(&sel), None);
        assert!(r.is_ok() && r.changed());
        assert!(r.project().workspace.queries.is_empty());
        assert_eq!(r.project().workspace.focus_query_id, "");
        assert_eq!(
            r.navigation(),
            Some(&QuerySelection {
                query_id: None,
                step_index: None
            })
        );
    }

    #[test]
    fn multi_input_append_loses_only_deleted_input() {
        let mut p = base();
        // Add a third query and an Append that lists both customers and the third.
        p.workspace.queries.push(
            serde_json::from_value(csv("extra", "Extra")).expect("extra query"),
        );
        let report = p.workspace.queries.iter_mut().find(|q| q.id == "report").unwrap();
        report.steps.push(TransformationStep::Append {
            other_query_ids: vec!["customers".into(), "extra".into()],
        });
        let PrepareRemoveQueryResult::Ok(prep) = prepare_remove_query(&p, "customers") else {
            panic!("expected ok")
        };
        assert!(prep.consequences.iter().any(|c| {
            c.operation == RemovalOperation::Append && c.action == RemovalAction::RemoveInput
        }));
        let r = remove_query(&p, "customers", None, Some(&prep.revision));
        let report = query(r.project(), "report");
        let append = report
            .steps
            .iter()
            .rev()
            .find_map(|s| match s {
                TransformationStep::Append { other_query_ids } => Some(other_query_ids.clone()),
                _ => None,
            })
            .expect("Append retained");
        assert_eq!(append, vec![crate::model::ObjectTarget::Local("extra".into())]);
    }

    /// Unsynchronized Sources used to rebuild the id HashSet per insert (O(n²)).
    /// 5k LoadCsv roots must stay comfortably sub-second on a quiet CI runner.
    #[test]
    fn sync_sources_from_queries_near_linear_for_large_unsynced_catalog() {
        use std::time::Instant;
        let n = 5_000usize;
        let queries: Vec<QueryDef> = (0..n)
            .map(|i| QueryDef {
                id: format!("q{i}"),
                name: format!("Q{i}"),
                steps: vec![TransformationStep::LoadCsv {
                    path: format!("/data/file_{i}.csv"),
                    path_kind: FilePathKind::default(),
                }],
                execution: Default::default(),
            })
            .collect();
        let t0 = Instant::now();
        let sources = sync_sources_from_queries(&[], &queries);
        let elapsed = t0.elapsed();
        assert_eq!(sources.len(), n);
        assert!(
            elapsed.as_millis() < 2_000,
            "unsynced sync_sources took {elapsed:?} for {n} queries (expected near-linear << 2s)"
        );
        // Second pass (already synced) stays cheap and idempotent.
        let t1 = Instant::now();
        let again = sync_sources_from_queries(&sources, &queries);
        assert_eq!(again.len(), n);
        assert!(t1.elapsed().as_millis() < 1_000, "synced resync too slow: {:?}", t1.elapsed());
    }
}
