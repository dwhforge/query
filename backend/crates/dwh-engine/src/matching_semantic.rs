//! The sole DWHQuery adapter for the independent dwhforge-matching domain engine.
//!
//! DWHQuery acquires rows and owns decisions and persistence. The library owns
//! semantic projection, retrieval, decision policy and the prepared RIGHT index.
//! No SQL, DuckDB or Host types are passed into the library itself.
use crate::{compile_ctes_for_execution, DbSession, MatchingPlan, DatasetMatchingRun};
use dwh_pipeline::{cte_name, quote_ident, ConnectionDef, SourceDef, Workspace};
use dwhforge_matching::{CandidateIndex, CandidateIndexBuilder, CompiledPlan, FieldValue,
    MappingState, MatchingContext, Record};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use ts_rs::TS;

static NEXT_SEMANTIC_RUN: AtomicU64 = AtomicU64::new(1);
const DEFAULT_RIGHT_MEMORY_BUDGET: u64 = 512 * 1024 * 1024;
const MAX_RUNS: usize = 8;
const QUERY_BATCH_SIZE: usize = 4096;

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SemanticPrepareRequest {
    /// This is the library's domain plan, serialized without re-defining its fields.
    #[ts(type = "unknown")]
    pub compiled_plan: serde_json::Value,
    #[ts(type = "unknown")]
    pub approved_context: serde_json::Value,
    #[serde(default)]
    #[ts(optional, type = "number")]
    pub right_memory_budget_bytes: Option<u64>,
}
#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SemanticRunReceipt {
    pub run_id: String,
    pub evidence_revision: String,
    #[ts(type = "number")]
    pub left_total: usize,
    #[ts(type = "number")]
    pub right_total: usize,
    pub retrieval_exhaustive: bool,
    pub retrieval_policy: String,
    pub checkpoint_revision: Option<String>,
    /// Frozen, validated plan contents are returned for exact project/checkpoint
    /// identity on Restore. This carries only definitions, never dataset rows.
    #[ts(type = "unknown")]
    pub compiled_plan: serde_json::Value,
    #[ts(type = "unknown")]
    pub physical_plan: serde_json::Value,
}
#[derive(Debug, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SemanticCandidatesRequest {
    pub run_id: String,
    pub left_id: String,
    pub evidence_revision: String,
    #[ts(type = "number")]
    pub top_k: usize,
}
#[derive(Debug, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SemanticCandidate {
    pub right_id: String,
    /// Library RRF score is for ordering only, not a match probability.
    pub retrieval_score: f64,
    pub retrieval_sources: Vec<String>,
    pub decision: String,
    pub relation: String,
    #[ts(type = "unknown")]
    pub evidence: serde_json::Value,
}
#[derive(Debug, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SemanticCandidatePage {
    pub run_id: String,
    pub evidence_revision: String,
    pub candidates: Vec<SemanticCandidate>,
    pub retrieval_exhaustive: bool,
    pub retrieval_policy: String,
    #[ts(type = "number")]
    pub right_universe: usize,
}
#[derive(Debug, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SemanticVerifyRequest {
    pub run_id: String,
    pub left_id: String,
    pub right_id: String,
    pub evidence_revision: String,
}
#[derive(Debug, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SemanticVerification {
    pub run_id: String,
    pub left_id: String,
    pub right_id: String,
    pub evidence_revision: String,
    pub decision: String,
    pub relation: String,
    #[ts(type = "unknown")]
    pub evidence: serde_json::Value,
}
#[derive(Debug, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SemanticDecisionRequest {
    pub verification: SemanticVerifyRequest,
    /// confirm | reject | defer | no_target | clear
    pub action: String,
    /// A user override of library Review/Reject needs a stated reason.
    #[serde(default)]
    #[ts(optional)]
    pub override_reason: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SemanticApprovedRow {
    pub left_id: String,
    pub right_id: String,
    pub output_values: Vec<Option<String>>,
    pub override_reason: Option<String>,
}
#[derive(Debug, Serialize, Deserialize, TS)]
#[serde(rename_all="camelCase", deny_unknown_fields)]
pub struct SemanticLeftPageRequest {
    pub run_id: String,
    pub evidence_revision: String,
    #[ts(type="number")]
    pub page: u64,
    #[ts(type="number")]
    pub page_size: u64,
}
#[derive(Debug, Serialize, Deserialize, TS)]
#[serde(rename_all="camelCase")]
pub struct SemanticLeftPage {
    pub ids: Vec<String>,
    #[ts(type="number")]
    pub total: usize,
    #[ts(type="number")]
    pub reviewed: usize,
}
#[derive(Debug, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SemanticRunArgs {
    pub run_id: String,
    pub evidence_revision: String,
}
#[derive(Debug, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SemanticCheckpointRequest {
    pub run_id: String,
    pub evidence_revision: String,
    pub slot: String,
    #[serde(default)]
    #[ts(optional)]
    pub expected_checkpoint_revision: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(rename_all="camelCase")]
pub struct SemanticCheckpointSummary {
    pub slot: String,
    pub run_id: String,
    pub evidence_revision: String,
    pub checkpoint_revision: String,
    #[ts(type="number")]
    pub left_total: usize,
    #[ts(type="number")]
    pub reviewed: usize,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
struct ReviewDecision {
    right_id: Option<String>,
    action: String,
    override_reason: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
struct SemanticSnapshot {
    schema_version: u32,
    plan: CompiledPlan,
    physical_plan: MatchingPlan,
    approved_context: MatchingContext,
    left: BTreeMap<String, Record>,
    right: Vec<Record>,
    right_outputs: BTreeMap<String, Vec<Option<String>>>,
    decisions: BTreeMap<String, ReviewDecision>,
    revision: String,
    right_memory_budget: usize,
}

/// The Host/session owns this handle. It is never cached by a global singleton.
/// The RIGHT index is immutable. Review decisions are separate Host-owned state.
pub(crate) struct SemanticPreparedRun {
    snapshot: SemanticSnapshot,
    state: MappingState,
    index: CandidateIndex,
    reviews: Mutex<BTreeMap<String, ReviewDecision>>,
    finalized: Mutex<bool>,
}
impl SemanticPreparedRun {
    fn check_revision(&self, supplied: &str) -> Result<(), String> {
        if self.snapshot.revision != supplied { return Err("stale semantic Matching evidence revision".into()); }
        Ok(())
    }
    fn verify(&self, request: &SemanticVerifyRequest) -> Result<SemanticVerification, String> {
        self.check_revision(&request.evidence_revision)?;
        let left = self.snapshot.left.get(&request.left_id).ok_or("LEFT not in frozen run")?;
        let right = self.index.record(&request.right_id).ok_or("RIGHT not in frozen run")?;
        let e = self.state.evaluate(left, right, None).map_err(|e| e.to_string())?;
        Ok(SemanticVerification {
            run_id: request.run_id.clone(), left_id: request.left_id.clone(),
            right_id: request.right_id.clone(), evidence_revision: self.snapshot.revision.clone(),
            decision: wire(&e.decision)?, relation: wire(&e.relation)?,
            evidence: serde_json::to_value(&e.evidence).map_err(|e| e.to_string())?,
        })
    }
    fn candidates(&self, request: &SemanticCandidatesRequest) -> Result<SemanticCandidatePage, String> {
        self.check_revision(&request.evidence_revision)?;
        if !(1..=200).contains(&request.top_k) { return Err("topK must be 1..200".into()); }
        let left = self.snapshot.left.get(&request.left_id).ok_or("LEFT not in frozen run")?;
        let candidates = self.index.search(&self.state, left, request.top_k, None, None)
            .map_err(|e| e.to_string())?.into_iter().map(|c| {
                Ok(SemanticCandidate {
                    right_id: c.result.right.id,
                    retrieval_score: c.score,
                    retrieval_sources: c.sources,
                    decision: wire(&c.result.decision)?,
                    relation: wire(&c.result.relation)?,
                    evidence: serde_json::to_value(&c.result.evidence).map_err(|e| e.to_string())?,
                })
            }).collect::<Result<Vec<_>, String>>()?;
        Ok(SemanticCandidatePage {
            run_id: request.run_id.clone(), evidence_revision: self.snapshot.revision.clone(),
            candidates, retrieval_exhaustive: false,
            retrieval_policy: "library_rrf_bounded_top_k".into(),
            right_universe: self.index.len(),
        })
    }
    fn decide(&self, request: &SemanticDecisionRequest) -> Result<(), String> {
        self.check_revision(&request.verification.evidence_revision)?;
        if *self.finalized.lock().map_err(|_|"semantic finalize lock poisoned")? {
            return Err("finalized semantic Mapping decisions are immutable".into());
        }
        if !self.snapshot.left.contains_key(&request.verification.left_id) {
            return Err("LEFT not in frozen run".into());
        }
        if !matches!(request.action.as_str(), "confirm" | "reject" | "defer" | "no_target" | "clear") {
            return Err("unknown review action".into());
        }
        let mut right = None;
        if request.action == "confirm" {
            let checked = self.verify(&request.verification)?;
            if checked.decision != "match" && request.override_reason.as_deref().map_or(true, |s| s.trim().len() < 8) {
                return Err("manual override of a non-match requires a reason (at least 8 chars)".into());
            }
            right = Some(request.verification.right_id.clone());
        } else if !request.verification.right_id.is_empty() {
            return Err("non-confirm action must have empty rightId".into());
        }
        let mut reviews = self.reviews.lock().map_err(|_| "semantic review lock poisoned")?;
        if request.action == "clear" { reviews.remove(&request.verification.left_id); }
        else { reviews.insert(request.verification.left_id.clone(), ReviewDecision {
            right_id: right, action: request.action.clone(), override_reason: request.override_reason.clone(),
        }); }
        Ok(())
    }
    fn approved(&self, revision: &str) -> Result<Vec<SemanticApprovedRow>, String> {
        self.check_revision(revision)?;
        let reviews = self.reviews.lock().map_err(|_| "semantic review lock poisoned")?;
        // Publication requires an explicit decision for *every* LEFT. No
        // partial publication or auto-approval based on retrieval rank.
        if reviews.len() != self.snapshot.left.len() || reviews.values().any(|d| d.action == "defer") {
            return Err("semantic Matching is not fully reviewed; publication blocked".into());
        }
        let mut out = Vec::new();
        for (left, decision) in reviews.iter() {
            if decision.action != "confirm" { continue; }
            let right = decision.right_id.as_ref().ok_or("confirm missing RIGHT identity")?;
            let request = SemanticVerifyRequest { run_id: "publication".into(), left_id: left.clone(),
                right_id: right.clone(), evidence_revision: revision.to_owned() };
            let checked = self.verify(&request)?;
            if checked.decision != "match" && decision.override_reason.as_deref().map_or(true, |s| s.trim().len() < 8) {
                return Err("invalid manual override of semantic policy".into());
            }
            let output_values = self.snapshot.right_outputs.get(right).ok_or("RIGHT outputs missing")?;
            out.push(SemanticApprovedRow { left_id: left.clone(), right_id: right.clone(),
                output_values: output_values.clone(), override_reason: decision.override_reason.clone() });
        }
        Ok(out)
    }
}
fn wire<T: Serialize>(v: &T) -> Result<String, String> {
    serde_json::to_value(v).map_err(|e| e.to_string())?.as_str()
        .map(str::to_owned).ok_or("invalid enum wire tag".into())
}
fn lookup(db: &DbSession, run_id: &str) -> Result<Arc<SemanticPreparedRun>, String> {
    db.semantic_runs.lock().map_err(|_| "semantic run registry poisoned")?
        .get(run_id).cloned().ok_or("semantic run missing or discarded".into())
}
fn typed_value(raw: Option<String>, type_name:&str)->Result<FieldValue,String>{
    let Some(text)=raw else {return Ok(FieldValue::Null)};
    let ty=type_name.to_ascii_uppercase();
    if ty=="BOOLEAN" || ty=="BOOL" {
        return match text.to_ascii_lowercase().as_str(){"true"=>Ok(FieldValue::Boolean(true)),
            "false"=>Ok(FieldValue::Boolean(false)),_=>Err("invalid Boolean field".into())};
    }
    if ["TINYINT","SMALLINT","INTEGER","BIGINT","UTINYINT","USMALLINT","UINTEGER","UBIGINT","HUGEINT"].contains(&ty.as_str()) {
        return Ok(text.parse::<i64>().map(FieldValue::Integer)
            .unwrap_or_else(|_| FieldValue::Decimal(text)));
    }
    if ty.starts_with("DECIMAL(") || ty.starts_with("NUMERIC(") {
        return Ok(FieldValue::Decimal(text));
    }
    if ty=="DATE" {return Ok(FieldValue::Date(text));}
    // Floating-point values are explicitly represented as a string-form decimal
    // rather than coercing through f64 in the identity domain. The library
    // rejects malformed decimal literals where exact semantics require them.
    if ["FLOAT","DOUBLE","REAL"].contains(&ty.as_str()) {
        return Ok(FieldValue::Text(text));
    }
    Ok(FieldValue::Text(text))
}
fn project_record(fields: &[String], values: Vec<(Option<String>,String)>,
    id_fields: &[String], domain_fields: &[String]) -> Result<(String,Record), String> {
    let values: BTreeMap<_,_> = fields.iter().cloned().zip(values).collect();
    let identity = id_fields.iter().map(|f| values.get(f).ok_or_else(||"identity field missing".to_string())?.0.clone()
        .ok_or_else(||"NULL in Matching identity".to_string())).collect::<Result<Vec<_>, String>>()?;
    let id = serde_json::to_string(&identity).map_err(|e| e.to_string())?;
    let record_fields=values.into_iter().filter(|(k,_)|domain_fields.contains(k))
        .map(|(k,(raw,ty))|Ok((k,typed_value(raw,&ty)?))).collect::<Result<_,String>>()?;
    let record = Record { id: id.clone(), fields: record_fields };
    Ok((id,record))
}
fn row_sql(query: &str, definitions: &str, last: usize, fields: &[String]) -> String {
    let projection = fields.iter().map(|f| {
        let col=quote_ident(f);
        format!("CAST(src.{col} AS VARCHAR), typeof(src.{col})")
    }).collect::<Vec<_>>().join(", ");
    format!("WITH {definitions} SELECT {projection} FROM {} src", cte_name(query,last))
}
fn acquire_side<F>(db: &DbSession, sql: &str, fields: &[String], mut consume: F) -> Result<(), String>
where F: FnMut(Vec<(Option<String>,String)>) -> Result<(), String> {
    db.with_conn(|conn| {
        let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
        let mut rows = stmt.query([]).map_err(|e| e.to_string())?;
        while let Some(row) = rows.next().map_err(|e| e.to_string())? {
            let values = (0..fields.len()).map(|i| {
                let raw=row.get::<_,Option<String>>(2*i).map_err(|e|e.to_string())?;
                let ty=row.get::<_,String>(2*i+1).map_err(|e|e.to_string())?;
                Ok((raw,ty))
            }).collect::<Result<Vec<_>,String>>()?;
            consume(values)?;
        }
        Ok(())
    })
}
fn validate_id(run_id: &str) -> Result<(), String> {
    if run_id.len() > 64 || run_id.is_empty() || !run_id.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'_') {
        return Err("invalid semantic run id".into());
    }
    Ok(())
}
fn semantic_revision_parts(plan:&CompiledPlan, approved:&MatchingContext, physical:&MatchingPlan,
    left:&BTreeMap<String,Record>,right:&[Record],outputs:&BTreeMap<String,Vec<Option<String>>>) -> Result<String,String> {
    let bytes=serde_json::to_vec(&(plan,approved,physical,left,right,outputs)).map_err(|e|e.to_string())?;
    Ok(format!("{:x}",Sha256::digest(bytes)))
}
fn semantic_revision(snapshot:&SemanticSnapshot)->Result<String,String>{
    semantic_revision_parts(&snapshot.plan,&snapshot.approved_context,&snapshot.physical_plan,
        &snapshot.left,&snapshot.right,&snapshot.right_outputs)
}
fn build_run(snapshot: SemanticSnapshot, budget: usize) -> Result<SemanticPreparedRun,String> {
    let state = snapshot.plan.activate(&snapshot.approved_context).map_err(|e|e.to_string())?;
    let mut builder = CandidateIndexBuilder::new(budget).map_err(|e|e.to_string())?;
    for chunk in snapshot.right.chunks(QUERY_BATCH_SIZE) {
        builder.push_batch(chunk.iter().cloned()).map_err(|e|e.to_string())?;
    }
    let index = builder.finish(None).map_err(|e|e.to_string())?;
    Ok(SemanticPreparedRun {
        reviews: Mutex::new(snapshot.decisions.clone()),
        finalized: Mutex::new(false),
        snapshot, state, index,
    })
}
fn receipt(run_id: String, run: &SemanticPreparedRun) -> SemanticRunReceipt {
    SemanticRunReceipt { run_id, evidence_revision:run.snapshot.revision.clone(),
        left_total:run.snapshot.left.len(),right_total:run.index.len(),
        compiled_plan:serde_json::to_value(&run.snapshot.plan)
            .expect("CompiledPlan is a serializable domain value"),
        physical_plan:serde_json::to_value(&run.snapshot.physical_plan)
            .expect("MatchingPlan is a serializable domain value"),
        retrieval_exhaustive:false,retrieval_policy:"library_rrf_bounded_top_k".into(), checkpoint_revision:None }
}
/// Acquire full LEFT and RIGHT directly from the authoritative workspace. No
/// dataset is ever passed through IPC as a giant array. Compile domain bindings
/// in the library; DWHQ only supplies named physical values and stable identities.
pub fn semantic_prepare_run(db: &DbSession, workspace: &Workspace,
    connections: &[ConnectionDef], sources: &[SourceDef], physical: &MatchingPlan,
    request: SemanticPrepareRequest) -> Result<SemanticRunReceipt,String> {
    let plan:CompiledPlan = serde_json::from_value(request.compiled_plan).map_err(|e|e.to_string())?;
    let approved:MatchingContext=serde_json::from_value(request.approved_context).map_err(|e|e.to_string())?;
    plan.activate(&approved).map_err(|e|e.to_string())?;
    let budget = request.right_memory_budget_bytes.unwrap_or(DEFAULT_RIGHT_MEMORY_BUDGET);
    let budget = usize::try_from(budget).map_err(|_|"RIGHT byte budget exceeds platform")?;
    if budget < 1024 { return Err("RIGHT memory budget below 1024 bytes".into()); }
    if physical.map_key_fields.is_empty() || physical.target_identity_fields.is_empty() || physical.outputs.is_empty() {
        return Err("physical Matching identity and output fields required".into());
    }
    let resolved=db.prepare_workspace(workspace, connections)?;
    let left_query=resolved.query(&physical.source_ref).ok_or("LEFT query missing")?;
    let right_query=resolved.query(&physical.target_ref).ok_or("RIGHT query missing")?;
    if left_query.steps.is_empty() || right_query.steps.is_empty() {return Err("empty source query".into());}
    let lcte=compile_ctes_for_execution(db,&resolved,connections,sources,&physical.source_ref)?;
    let rcte=compile_ctes_for_execution(db,&resolved,connections,sources,&physical.target_ref)?;
    let mut left_fields=approved.left.iter().map(|x|x.name.clone()).collect::<Vec<_>>();
    let mut right_fields=approved.right.iter().map(|x|x.name.clone()).collect::<Vec<_>>();
    for key in &physical.map_key_fields { if !left_fields.contains(key) {left_fields.push(key.clone());} }
    for key in physical.target_identity_fields.iter().chain(&physical.outputs) {
        if !right_fields.contains(key) {right_fields.push(key.clone());}
    }
    let mut left = BTreeMap::new();
    let left_domain=approved.left.iter().map(|f|f.name.clone()).collect::<Vec<_>>();
    let right_domain=approved.right.iter().map(|f|f.name.clone()).collect::<Vec<_>>();
    let lsql=row_sql(&physical.source_ref,&lcte.definitions,left_query.steps.len()-1,&left_fields);
    acquire_side(db,&lsql,&left_fields,|values|{
        let (id,record)=project_record(&left_fields,values,&physical.map_key_fields,&left_domain)?;
        if let Some(existing)=left.insert(id.clone(),record.clone()) {
            if existing != record {return Err(format!("conflicting LEFT fields for Mapping identity {id}"));}
        }
        Ok(())
    })?;
    let mut right=BTreeMap::new();
    let mut outputs=BTreeMap::new();
    let rsql=row_sql(&physical.target_ref,&rcte.definitions,right_query.steps.len()-1,&right_fields);
    let mut estimated:usize=0;
    acquire_side(db,&rsql,&right_fields,|values|{
        let (id,record)=project_record(&right_fields,values.clone(),&physical.target_identity_fields,&right_domain)?;
        let value_map:BTreeMap<_,_>=right_fields.iter().cloned().zip(values).collect();
        let output=physical.outputs.iter().map(|name|value_map.get(name).map(|(v,_)|v.clone())
            .ok_or("Matching output field missing")).collect::<Result<Vec<_>,_>>()?;
        if output.iter().any(Option::is_none) {return Err("NULL in Matching output".into());}
        if let Some(existing)=right.insert(id.clone(),record.clone()) {
            if existing!=record || outputs[&id]!=output {return Err("conflicting RIGHT identity".into());}
        } else {
            estimated=estimated.saturating_add(256+record.id.len()+record.fields.iter().map(|(k,v)|k.len()+v.text().map_or(0,|s|s.len())+96).sum::<usize>());
            if estimated>budget {return Err("RIGHT acquisition exceeds explicit memory budget".into());}
            outputs.insert(id,output);
        }
        Ok(())
    })?;
    let right:Vec<_>=right.into_values().collect();
    let revision=semantic_revision_parts(&plan,&approved,physical,&left,&right,&outputs)?;
    let run_id=format!("r{}_{}",std::process::id(),NEXT_SEMANTIC_RUN.fetch_add(1,Ordering::Relaxed));
    let snapshot=SemanticSnapshot {schema_version:1,plan,physical_plan:physical.clone(),approved_context:approved,
        left,right,right_outputs:outputs,decisions:BTreeMap::new(),revision,right_memory_budget:budget};
    let run=Arc::new(build_run(snapshot,budget)?);
    let mut registry=db.semantic_runs.lock().map_err(|_|"semantic registry poisoned")?;
    if registry.len()>=MAX_RUNS {return Err("semantic run limit reached: discard a run first".into());}
    registry.insert(run_id.clone(),run.clone());
    Ok(receipt(run_id,&run))
}
pub fn semantic_candidates(db: &DbSession, request:SemanticCandidatesRequest)->Result<SemanticCandidatePage,String>{
    validate_id(&request.run_id)?;
    lookup(db,&request.run_id)?.candidates(&request)
}
pub fn semantic_verify(db:&DbSession, request:SemanticVerifyRequest)->Result<SemanticVerification,String>{
    validate_id(&request.run_id)?;
    lookup(db,&request.run_id)?.verify(&request)
}
pub fn semantic_decide(db:&DbSession,request:SemanticDecisionRequest)->Result<bool,String>{
    validate_id(&request.verification.run_id)?;
    lookup(db,&request.verification.run_id)?.decide(&request)?;
    Ok(true)
}
pub fn semantic_left_page(db:&DbSession,request:SemanticLeftPageRequest)->Result<SemanticLeftPage,String>{
    validate_id(&request.run_id)?;
    let run=lookup(db,&request.run_id)?;
    run.check_revision(&request.evidence_revision)?;
    if request.page_size==0 || request.page_size>200 {return Err("pageSize must be 1..200".into());}
    let offset=request.page.checked_mul(request.page_size).ok_or("page overflow")? as usize;
    let reviews=run.reviews.lock().map_err(|_|"semantic review lock poisoned")?;
    Ok(SemanticLeftPage{ids:run.snapshot.left.keys().skip(offset).take(request.page_size as usize).cloned().collect(),
        total:run.snapshot.left.len(),reviewed:reviews.len()})
}

/// Finalize a fully reviewed semantic run into the existing KeyMap writer's
/// *verified* approved-page protocol. No RRF score is written as probability.
/// This is the only serialization bridge to DWHQuery's storage contract; it
/// contains no semantic algorithm and no model decisions.
pub fn semantic_finalize(db:&DbSession,request:SemanticRunArgs)->Result<DatasetMatchingRun,String>{
    validate_id(&request.run_id)?;
    let run=lookup(db,&request.run_id)?;
    let mut finalized=run.finalized.lock().map_err(|_|"semantic finalize lock poisoned")?;
    let already_finalized=*finalized;
    let approved=run.approved(&request.evidence_revision)?;
    let reviews=run.reviews.lock().map_err(|_|"semantic reviews poisoned")?.clone();
    let id=&request.run_id;
    let plan_json=serde_json::to_string(&run.snapshot.physical_plan).map_err(|e|e.to_string())?;
    let left_total=run.snapshot.left.len() as u64;
    let right_total=run.index.len() as u64;
    let mut rights=BTreeMap::new();
    for (i,right) in run.index.records().iter().enumerate(){rights.insert(right.id.clone(),(i+1) as i64);}
    let mut numbers=BTreeMap::new();
    for (i,left) in run.snapshot.left.keys().enumerate(){numbers.insert(left.clone(),(i+1) as i64);}
    if !already_finalized {db.with_conn(|conn|{
        conn.execute_batch("BEGIN TRANSACTION").map_err(|e|e.to_string())?;
        let operation=(||{
            conn.execute_batch(&format!("                CREATE TEMP TABLE __dwh_match_l_{id} (__matching_row_id BIGINT, __source_rows BIGINT, __source_conflict BOOLEAN);                CREATE TEMP TABLE __dwh_match_r_{id} (__matching_row_id BIGINT);                CREATE TEMP TABLE __dwh_match_p_{id} (left_id BIGINT,right_id BIGINT,target_identity VARCHAR,outputs VARCHAR,score DOUBLE,candidate_count BIGINT,above_count BIGINT);                CREATE TEMP TABLE __dwh_match_s_{id} (left_id BIGINT,map_key VARCHAR,source_rows BIGINT,right_id BIGINT,target_identity VARCHAR,outputs VARCHAR,score DOUBLE,alternatives BIGINT,state VARCHAR);                CREATE TEMP TABLE __dwh_match_d_{id} (left_id BIGINT PRIMARY KEY,right_id BIGINT,action VARCHAR NOT NULL);                CREATE TEMP TABLE __dwh_match_m_{id} (plan_json VARCHAR,minimum_score DOUBLE,batch_budget BIGINT,left_processed BIGINT,right_total BIGINT);"
            )).map_err(|e|e.to_string())?;
            conn.execute(&format!("INSERT INTO __dwh_match_m_{id} VALUES (?1,0,1,?2,?3)"),
                duckdb::params![plan_json,left_total as i64,right_total as i64]).map_err(|e|e.to_string())?;
            for (name,n) in &numbers {
                conn.execute(&format!("INSERT INTO __dwh_match_l_{id} VALUES (?1,1,false)"),duckdb::params![n]).map_err(|e|e.to_string())?;
                let decision=reviews.get(name).ok_or("Missing semantic review decision")?;
                let rid=decision.right_id.as_ref().and_then(|id|rights.get(id)).copied();
                let (target,output) = match decision.right_id.as_deref(){
                    Some(right)=>{
                        let data=run.snapshot.right_outputs.get(right).ok_or("RIGHT output missing")?;
                        (Some(right.to_owned()),Some(serde_json::to_string(data).map_err(|e|e.to_string())?))
                    },None=>(None,None)
                };
                let state=if decision.action=="confirm" {"proposed"}else{"unmatched"};
                conn.execute(&format!("INSERT INTO __dwh_match_s_{id} VALUES (?1,?2,1,?3,?4,?5,NULL,0,?6)"),
                    duckdb::params![n,name,rid,target,output,state]).map_err(|e|e.to_string())?;
                conn.execute(&format!("INSERT INTO __dwh_match_d_{id} VALUES (?1,?2,?3)"),
                    duckdb::params![n,rid,decision.action]).map_err(|e|e.to_string())?;
            }
            for n in rights.values() {
                conn.execute(&format!("INSERT INTO __dwh_match_r_{id} VALUES (?1)"),duckdb::params![n]).map_err(|e|e.to_string())?;
            }
            for row in &approved {
                let n=*numbers.get(&row.left_id).ok_or("LEFT identity missing")?;
                let rid=*rights.get(&row.right_id).ok_or("RIGHT identity missing")?;
                let outputs=serde_json::to_string(&row.output_values).map_err(|e|e.to_string())?;
                conn.execute(&format!("INSERT INTO __dwh_match_p_{id} VALUES (?1,?2,?3,?4,NULL,1,0)"),
                    duckdb::params![n,rid,row.right_id,outputs]).map_err(|e|e.to_string())?;
            }
            conn.execute_batch("COMMIT").map_err(|e|e.to_string())
        })();
        if operation.is_err(){let _=conn.execute_batch("ROLLBACK");}
        operation
    })?; *finalized=true; }
    Ok(DatasetMatchingRun{run_id:id.clone(),left_total,left_source_rows:left_total,
        conflicting_source_keys:0,right_total,candidate_pairs:approved.len() as u64,
        above_threshold_pairs:0,reused_targets:0,proposed_sources:approved.len() as u64,
        ambiguous_sources:0,below_threshold_sources:0,unmatched_sources:left_total-approved.len() as u64,
        candidate_policy:"semantic_library_rrf_top_k_non_exhaustive".into(),source_coverage:"complete".into(),
        candidate_search_exhaustive:false,inputs_transactionally_snapshotted:false,minimum_score:0.0})
}

pub fn semantic_approved(db:&DbSession,request:SemanticRunArgs)->Result<Vec<SemanticApprovedRow>,String>{
    validate_id(&request.run_id)?;
    lookup(db,&request.run_id)?.approved(&request.evidence_revision)
}
pub fn semantic_drop(db:&DbSession,request:SemanticRunArgs)->Result<bool,String>{
    validate_id(&request.run_id)?;
    let mut registry=db.semantic_runs.lock().map_err(|_|"semantic registry poisoned")?;
    let handle=registry.get(&request.run_id).ok_or("semantic run missing")?;
    handle.check_revision(&request.evidence_revision)?;
    Ok(registry.remove(&request.run_id).is_some())
}
/// Durable checkpoint is explicitly requested. Indexes are reconstructed from
/// immutable input rows on restore; no transient indexes are serialized.
pub fn semantic_checkpoint(db:&DbSession,root:&Path,request:SemanticCheckpointRequest)->Result<String,String>{
    validate_id(&request.run_id)?;
    let run=lookup(db,&request.run_id)?;
    run.check_revision(&request.evidence_revision)?;
    validate_id(&request.slot)?;
    let folder=root;
    std::fs::create_dir_all(folder).map_err(|e|e.to_string())?;
    let mut snapshot=run.snapshot.clone();
    snapshot.decisions=run.reviews.lock().map_err(|_|"semantic reviews poisoned")?.clone();
    let data=serde_json::to_vec(&snapshot).map_err(|e|e.to_string())?;
    let final_path=folder.join(format!("semantic_{}.json",request.slot));
    let stage_path=folder.join(format!(".semantic_{}_{}_{}.tmp",request.slot,request.run_id,std::process::id()));
    if final_path.is_file() {
        let bytes=std::fs::read(&final_path).map_err(|e|e.to_string())?;
        let old_rev=format!("{:x}",Sha256::digest(&bytes));
        if request.expected_checkpoint_revision.as_deref()!=Some(old_rev.as_str()) {
            return Err("checkpoint changed: restore latest before overwriting".into());
        }
    } else if request.expected_checkpoint_revision.is_some() {
        return Err("checkpoint was deleted or moved".into());
    }
    let revision=format!("{:x}",Sha256::digest(&data));
    std::fs::write(&stage_path,data).map_err(|e|e.to_string())?;
    std::fs::rename(&stage_path,&final_path).map_err(|e|e.to_string())?;
    Ok(revision)
}
pub fn semantic_restore(db:&DbSession,root:&Path,request:SemanticCheckpointRequest)->Result<SemanticRunReceipt,String>{
    validate_id(&request.slot)?;
    let file=root.join(format!("semantic_{}.json",request.slot));
    let bytes=std::fs::read(file).map_err(|e|e.to_string())?;
    let snapshot:SemanticSnapshot=serde_json::from_slice(&bytes).map_err(|e|e.to_string())?;
    let expected=semantic_revision(&snapshot)?;
    if snapshot.schema_version!=1 || snapshot.revision!=expected {
        return Err("invalid or tampered semantic checkpoint revision".into());
    }
    let budget=snapshot.right_memory_budget;
    let run=Arc::new(build_run(snapshot,budget)?);
    let id=format!("r{}_{}",std::process::id(),NEXT_SEMANTIC_RUN.fetch_add(1,Ordering::Relaxed));
    let mut reg=db.semantic_runs.lock().map_err(|_|"semantic registry poisoned")?;
    if reg.len()>=MAX_RUNS{return Err("semantic run limit exceeded".into());}
    reg.insert(id.clone(),run.clone());
    let mut out=receipt(id,&run);
    out.checkpoint_revision=Some(format!("{:x}",Sha256::digest(&bytes)));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stale_identity_does_not_reuse_unrelated_run() {
        let db=DbSession::new().unwrap();
        assert!(semantic_candidates(&db,SemanticCandidatesRequest{
            run_id:"r_missing".into(),left_id:"x".into(),evidence_revision:"x".into(),top_k:5,
        }).is_err());
    }
    #[test]
    fn semantic_review_checkpoint_restore_and_dataset_mapping_publication_gate() {
        use crate::{MatchingAmbiguityPolicy, MatchingScopeKind};
        let db=DbSession::new().unwrap();
        let context:MatchingContext=serde_json::from_value(serde_json::json!({
            "description":"Exact field entity", "semantic":{"id":"entity","dimensions":[
                {"id":"entity","kind":"exact","policy":"equal","required":true}
            ]},"left":[{"name":"entity_id"}],"right":[{"name":"entity_id"}],
            "bindings":[{"dimension":"entity","left":["entity_id"],"right":["entity_id"]}]
        })).unwrap();
        let plan=CompiledPlan{version:1,compiler:"test".into(),context:context.clone()};
        let physical=MatchingPlan{
            source_ref:"s".into(),target_ref:"t".into(),map_key_fields:vec!["src".into()],
            target_identity_fields:vec!["key".into()],outputs:vec!["out".into()],
            comparisons:vec![],normalization:vec![],
            ambiguity:MatchingAmbiguityPolicy::LeaveForManual,scope:MatchingScopeKind::Full,
            semantic_revision:1,ui_revision:0,
        };
        let left_id="[\"SRC\"]".to_string();
        let right_id="[\"TGT\"]".to_string();
        let mk=|id:String|Record{id,fields:[("entity_id".into(),FieldValue::Text("A".into()))]
            .into_iter().collect()};
        let left=[(left_id.clone(),mk(left_id.clone()))].into_iter().collect();
        let right=vec![mk(right_id.clone())];
        let outputs=[(right_id.clone(),vec![Some("TGT".into())])].into_iter().collect();
        let revision=semantic_revision_parts(&plan,&context,&physical,&left,&right,&outputs).unwrap();
        let snapshot=SemanticSnapshot{schema_version:1,plan,physical_plan:physical,
            approved_context:context,left,right,right_outputs:outputs,
            decisions:BTreeMap::new(),revision:revision.clone(),right_memory_budget:10_000_000};
        let run_id="rsemantic_regression";
        let run=Arc::new(build_run(snapshot,10_000_000).unwrap());
        db.semantic_runs.lock().unwrap().insert(run_id.into(),run);
        let candidate=semantic_candidates(&db,SemanticCandidatesRequest{
            run_id:run_id.into(),left_id:left_id.clone(),evidence_revision:revision.clone(),top_k:3,
        }).unwrap();
        assert!(!candidate.retrieval_exhaustive);
        assert_eq!(candidate.candidates.len(),1);
        assert_eq!(candidate.candidates[0].right_id,right_id);
        let verify=SemanticVerifyRequest{run_id:run_id.into(),left_id:left_id.clone(),
            right_id:right_id.clone(),evidence_revision:revision.clone()};
        assert_eq!(semantic_verify(&db,SemanticVerifyRequest{evidence_revision:revision.clone(),..verify.clone()}).unwrap().decision,"match");
        assert!(semantic_verify(&db,SemanticVerifyRequest{evidence_revision:"stale".into(),..verify.clone()}).is_err());
        assert!(semantic_finalize(&db,SemanticRunArgs{run_id:run_id.into(),evidence_revision:revision.clone()}).is_err(),
            "never stage Mapping until every LEFT has an explicit human decision");
        semantic_decide(&db,SemanticDecisionRequest{verification:verify,
            action:"confirm".into(),override_reason:None}).unwrap();
        let root=std::env::temp_dir().join(format!("matching_semantic_{}_{}",std::process::id(),
            NEXT_SEMANTIC_RUN.fetch_add(1,Ordering::Relaxed)));
        let _=std::fs::remove_dir_all(&root);
        let saved=semantic_checkpoint(&db,&root,SemanticCheckpointRequest{
            run_id:run_id.into(),evidence_revision:revision.clone(),slot:"regression".into(),
            expected_checkpoint_revision:None,
        }).unwrap();
        let restored=semantic_restore(&db,&root,SemanticCheckpointRequest{
            run_id:String::new(),evidence_revision:String::new(),slot:"regression".into(),
            expected_checkpoint_revision:None,
        }).unwrap();
        assert_ne!(restored.run_id,run_id);
        assert_eq!(semantic_approved(&db,SemanticRunArgs{
            run_id:restored.run_id.clone(),evidence_revision:revision.clone(),
        }).unwrap().len(),1);
        assert!(semantic_discard_checkpoint(&root,"regression","stale").is_err());
        assert!(semantic_discard_checkpoint(&root,"regression",&saved).unwrap());
        assert!(semantic_restore(&db,&root,SemanticCheckpointRequest{
            run_id:String::new(),evidence_revision:String::new(),slot:"regression".into(),
            expected_checkpoint_revision:None,
        }).is_err());
        let finished=semantic_finalize(&db,SemanticRunArgs{
            run_id:run_id.into(),evidence_revision:revision.clone(),
        }).unwrap();
        assert_eq!(finished.proposed_sources,1);
        assert!(!finished.candidate_search_exhaustive);
        let page=crate::dataset_matching_approved_page(&db,run_id,0,20).unwrap();
        assert_eq!(page.total,1);
        assert_eq!(page.rows[0].map_key,left_id);
        assert_eq!(page.rows[0].outputs,"[\"TGT\"]");
        assert!(semantic_decide(&db,SemanticDecisionRequest{
            verification:SemanticVerifyRequest{run_id:run_id.into(),left_id,
                right_id,evidence_revision:revision},action:"clear".into(),override_reason:None,
        }).is_err(),"finalized decisions are immutable");
        crate::drop_dataset_matching_run(&db,run_id).unwrap();
        let _=std::fs::remove_dir_all(root);
    }

    #[test]
    fn independent_library_plan_is_approved_exactly() {
        let ctx=serde_json::json!({"description":"exact entity", "semantic":{"id":"entity","dimensions":[
            {"id":"entity","kind":"exact","policy":"equal","required":true}
        ]},"left":[{"name":"entity_id"}],"right":[{"name":"entity_id"}],
            "bindings":[{"dimension":"entity","left":["entity_id"],"right":["entity_id"]}]});
        let context:MatchingContext=serde_json::from_value(ctx).unwrap();
        let plan=CompiledPlan{version:1,compiler:"integration".into(),context:context.clone()};
        assert!(plan.activate(&context).is_ok());
        let mut different=context.clone();different.semantic.id="forged".into();
        assert!(plan.activate(&different).is_err());
    }
}

/// Deletion is revision guarded so Discard cannot remove another operator's
/// updated checkpoint at the same project slot.
pub fn semantic_discard_checkpoint(root:&Path,slot:&str,expected_revision:&str)->Result<bool,String>{
    validate_id(slot)?;
    let file=root.join(format!("semantic_{slot}.json"));
    if !file.is_file(){return Ok(false);}
    let bytes=std::fs::read(&file).map_err(|e|e.to_string())?;
    let saved:SemanticSnapshot=serde_json::from_slice(&bytes).map_err(|e|e.to_string())?;
    if format!("{:x}",Sha256::digest(&bytes))!=expected_revision || semantic_revision(&saved)?!=saved.revision {
        return Err("checkpoint was changed: discard refused".into());
    }
    std::fs::remove_file(file).map_err(|e|e.to_string())?;
    Ok(true)
}

/// The Host resolves the project-owned root and never accepts arbitrary
/// filesystem paths from the renderer.
pub fn semantic_list_checkpoints(root:&Path)->Result<Vec<SemanticCheckpointSummary>,String>{
    if !root.exists(){return Ok(Vec::new());}
    let mut result=Vec::new();
    for entry in std::fs::read_dir(root).map_err(|e|e.to_string())? {
        let path=entry.map_err(|e|e.to_string())?.path();
        let Some(name)=path.file_name().and_then(|n|n.to_str())else{continue};
        if !name.starts_with("semantic_") || !name.ends_with(".json") || !path.is_file(){continue;}
        let slot=name.strip_prefix("semantic_").and_then(|n|n.strip_suffix(".json")).ok_or("invalid checkpoint name")?;
        if validate_id(slot).is_err(){continue;}
        let data=std::fs::read(&path).map_err(|e|e.to_string())?;
        let snapshot:SemanticSnapshot=serde_json::from_slice(&data).map_err(|e|e.to_string())?;
        if semantic_revision(&snapshot)?!=snapshot.revision {continue;}
        result.push(SemanticCheckpointSummary{
            slot:slot.into(),run_id:"".into(),evidence_revision:snapshot.revision,
            checkpoint_revision:format!("{:x}",Sha256::digest(&data)),
            left_total:snapshot.left.len(),reviewed:snapshot.decisions.len(),
        });
    }
    result.sort_by(|a,b|a.slot.cmp(&b.slot));
    Ok(result)
}
