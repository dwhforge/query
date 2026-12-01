//! Authoring graph projection: tolerant of incomplete drafts and external references.
//! Compilation remains strict in `graph`; this projection is read-only and pure.
use crate::model::{KeyMapDef, KeyMapStorage, ObjectTarget, TransformationStep, Workspace};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use ts_rs::TS;

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct GraphProjection {
    /// One entry per declared query, in document order.
    pub queries: Vec<GraphNode>,
    /// Missing local references and external references are kept as unresolved nodes.
    pub unresolved: Vec<String>,
    /// Calculated only for requested roots, avoiding quadratic all-pairs closures.
    pub reverse_closures: HashMap<String, Vec<String>>,
    /// Upstream closures requested by the consumer; include missing/external identities.
    pub upstream_closures: HashMap<String, Vec<String>>,
    /// Every authoring dependency edge in document order (query, then step, then reference
    /// order). Not deduplicated: consumers that need step-ordered walks read this, never steps.
    pub edges: Vec<GraphEdge>,
    /// For each requested upstream root, ids of Mappings Applied by any known query in the
    /// closure (sorted). Tolerant of missing/external identities.
    pub upstream_key_maps: HashMap<String, Vec<String>>,
    /// Schema-basis evidence for each requested `basis_roots` entry (strict; may be an error).
    pub basis: HashMap<String, GraphBasisResult>,
}

/// Why an authoring edge exists. `QueryMap` is a query-backed Mapping Applied by the step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum GraphEdgeKind {
    FromQuery,
    Join,
    Append,
    SqlPlaceholder,
    QueryMap,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct GraphEdge {
    pub from_query_id: String,
    /// Target identity as written: local query id, `xref:…`, or an unknown/empty draft id.
    pub to_id: String,
    pub step_index: u32,
    pub kind: GraphEdgeKind,
}

/// Fingerprints of a query and its known transitive upstreams, plus Applied Mapping definitions
/// (ADR-0038). Compared only against evidence produced by this same function.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct GraphBasisEvidence {
    pub defs: HashMap<String, String>,
    pub maps: HashMap<String, String>,
}

/// Explicit success/refusal for one basis root. Refusal never degrades to partial evidence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum GraphBasisResult {
    Ok { defs: HashMap<String, String>, maps: HashMap<String, String> },
    Error { error: String },
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct GraphNode {
    pub id: String,
    /// Ordered, deduplicated dependencies; unresolved targets are not silently dropped.
    pub upstream: Vec<String>,
}

pub fn target_key(target: &ObjectTarget) -> String {
    match target {
        ObjectTarget::Local(id) => id.clone(),
        ObjectTarget::External { reference_id, kind, id } => {
            format!("xref:{reference_id}:{}:{id}", kind.as_str())
        }
    }
}

/// Typed authoring edges of one step, in reference order. Single extraction point (ADR-0056).
pub fn step_edges(step: &TransformationStep, ws: &Workspace, query_maps: bool) -> Vec<(GraphEdgeKind, String)> {
    match step {
        TransformationStep::FromQuery { query_id } => vec![(GraphEdgeKind::FromQuery, target_key(query_id))],
        TransformationStep::Join { right_query_id, .. } => vec![(GraphEdgeKind::Join, target_key(right_query_id))],
        TransformationStep::Append { other_query_ids } => other_query_ids.iter()
            .map(|t| (GraphEdgeKind::Append, target_key(t))).collect(),
        TransformationStep::SqlModel { raw_sql } | TransformationStep::CustomSql { raw_sql } => {
            super::graph::extract_query_placeholders_pub(raw_sql).into_iter()
                .map(|id| (GraphEdgeKind::SqlPlaceholder, id)).collect()
        }
        TransformationStep::ApplyKeyMap { map_id, .. } if query_maps => {
            let id = target_key(map_id);
            ws.key_maps.iter().find(|m| m.id == id)
                .and_then(|m| match &m.storage {
                    KeyMapStorage::Query { query_id } => {
                        let query = query_id.trim();
                        if query.is_empty() { None } else { Some(vec![(GraphEdgeKind::QueryMap, query.to_owned())]) }
                    }
                    _ => None,
                }).unwrap_or_default()
        }
        _ => vec![],
    }
}

pub fn step_dependencies(step: &TransformationStep, ws: &Workspace, query_maps: bool) -> Vec<String> {
    step_edges(step, ws, query_maps).into_iter().map(|(_, id)| id).collect()
}

/// Ordered dependency ids of a whole query (not deduplicated, empty ids preserved).
pub fn step_upstream_ids(query: &crate::model::QueryDef, ws: &Workspace, query_maps: bool) -> Vec<String> {
    query.steps.iter().flat_map(|step| step_dependencies(step, ws, query_maps)).collect()
}

fn applied_map_id(step: &TransformationStep) -> Option<String> {
    match step {
        TransformationStep::ApplyKeyMap { map_id, .. } => Some(target_key(map_id)),
        _ => None,
    }
}

/// Mapping definition identity for dependency basis (ADR-0038 nested Apply).
/// - seed: schema + exact entry content (affects upstream Apply computation)
/// - query/source/ref: schema/binding only — never warehouse content.
pub fn key_map_definition_fingerprint(map: &KeyMapDef) -> String {
    let from = if map.from_columns.is_empty() { vec!["from".to_owned()] } else { map.from_columns.clone() };
    let outs = if map.output_columns.is_empty() { vec!["to".to_owned()] } else { map.output_columns.clone() };
    let time_mode = serde_json::to_value(&map.time_mode).unwrap_or(serde_json::Value::Null);
    let storage = serde_json::to_value(&map.storage).unwrap_or(serde_json::Value::Null);
    let schema = serde_json::json!({
        "from_columns": from, "output_columns": outs,
        "editable_columns": map.editable_columns, "time_mode": time_mode,
        "valid_from_column": map.valid_from_column, "valid_to_column": map.valid_to_column,
        "storage": storage,
    });
    if !matches!(map.storage, KeyMapStorage::Seed) {
        return serde_json::json!({ "schema": schema }).to_string();
    }
    let mut rows: Vec<String> = map.entries.iter().map(|e| serde_json::json!({
        "from_parts": e.from_parts, "output_values": e.output_values, "attrs": e.attrs,
    }).to_string()).collect();
    rows.sort();
    serde_json::json!({ "schema": schema, "rows": rows }).to_string()
}

/// Schema basis for `root` and its transitive known upstreams (query-backed Mappings followed),
/// plus definitions of Mappings Applied along that walk. Refuses missing/external/unknown
/// identities instead of guessing (conservative outside the supported create graph).
pub fn basis_query_fingerprints(ws: &Workspace, root: &str) -> Result<GraphBasisEvidence, String> {
    if !ws.queries.iter().any(|q| q.id == root) {
        return Err(format!("Query “{root}” is missing."));
    }
    let by_id: HashMap<&str, &crate::model::QueryDef> = ws.queries.iter().map(|q| (q.id.as_str(), q)).collect();
    let key_maps: HashMap<&str, &KeyMapDef> = ws.key_maps.iter().map(|m| (m.id.as_str(), m)).collect();
    let mut defs = HashMap::new();
    let mut maps = HashMap::new();
    let mut seen_queries: HashSet<String> = HashSet::new();
    let mut seen_maps: HashSet<String> = HashSet::new();
    let mut stack = vec![root.to_owned()];
    while let Some(id) = stack.pop() {
        if !seen_queries.insert(id.clone()) { continue; }
        if id.starts_with("xref:") {
            return Err(format!("External upstream “{id}” is outside the supported create graph."));
        }
        let Some(query) = by_id.get(id.as_str()) else {
            return Err(format!("Upstream query “{id}” is missing — cannot confirm schema basis."));
        };
        defs.insert(id.clone(), serde_json::to_string(&query.steps).map_err(|e| e.to_string())?);
        for step in &query.steps {
            let Some(mid) = applied_map_id(step) else { continue };
            if mid.is_empty() || seen_maps.contains(&mid) { continue; }
            let Some(km) = key_maps.get(mid.as_str()) else {
                return Err(format!("Applied Mapping “{mid}” is missing — cannot confirm basis."));
            };
            maps.insert(mid.clone(), key_map_definition_fingerprint(km));
            seen_maps.insert(mid);
        }
        let deps = step_upstream_ids(query, ws, true);
        stack.extend(deps.into_iter().rev());
    }
    Ok(GraphBasisEvidence { defs, maps })
}

pub fn project_graph(ws: &Workspace, query_maps: bool, reverse_roots: &[String]) -> GraphProjection {
    project_graph_with_roots(ws, query_maps, reverse_roots, &[])
}

/// Batch reverse and forward reachability in one traversal of the document.
/// This is authoring evidence, not compilation or a resolved-reference guarantee.
pub fn project_graph_with_roots(
    ws: &Workspace, query_maps: bool, reverse_roots: &[String], upstream_roots: &[String],
) -> GraphProjection {
    project_graph_with_basis(ws, query_maps, reverse_roots, upstream_roots, &[])
}

/// As [`project_graph_with_roots`], plus schema-basis evidence for `basis_roots` only
/// (always follows query-backed Mappings, independent of `query_maps`).
pub fn project_graph_with_basis(
    ws: &Workspace, query_maps: bool, reverse_roots: &[String], upstream_roots: &[String],
    basis_roots: &[String],
) -> GraphProjection {
    let known: HashSet<&str> = ws.queries.iter().map(|q| q.id.as_str()).collect();
    let mut upstream: HashMap<String, Vec<String>> = HashMap::new();
    let mut reverse: HashMap<String, Vec<String>> = HashMap::new();
    let mut unresolved: HashSet<String> = HashSet::new();
    let mut edges: Vec<GraphEdge> = Vec::new();
    for query in &ws.queries {
        let mut seen = HashSet::new();
        let start = edges.len();
        for (step_index, step) in query.steps.iter().enumerate() {
            for (kind, to_id) in step_edges(step, ws, query_maps) {
                edges.push(GraphEdge { from_query_id: query.id.clone(), to_id, step_index: step_index as u32, kind });
            }
        }
        let deps: Vec<String> = edges[start..].iter().map(|e| e.to_id.clone())
            .filter(|id| !id.is_empty() && seen.insert(id.clone()))
            .collect();
        for dep in &deps {
            reverse.entry(dep.clone()).or_default().push(query.id.clone());
            if !known.contains(dep.as_str()) || dep.starts_with("xref:") {
                unresolved.insert(dep.clone());
            }
        }
        upstream.entry(query.id.clone()).or_insert(deps);
    }
    let queries: Vec<GraphNode> = ws.queries.iter().map(|query| GraphNode {
        id: query.id.clone(), upstream: upstream.remove(&query.id).unwrap_or_default(),
    }).collect();
    let mut reverse_closures = HashMap::new();
    for root in reverse_roots {
        let mut visited = HashSet::new();
        let mut stack = vec![root.clone()];
        while let Some(id) = stack.pop() {
            if !visited.insert(id.clone()) { continue; }
            if let Some(children) = reverse.get(&id) {
                stack.extend(children.iter().cloned());
            }
        }
        let mut downstream: Vec<String> = visited.into_iter().collect();
        downstream.sort();
        reverse_closures.insert(root.clone(), downstream);
    }
    let forward: HashMap<&str, &[String]> = queries.iter()
        .map(|node: &GraphNode| (node.id.as_str(), node.upstream.as_slice())).collect();
    let by_id: HashMap<&str, &crate::model::QueryDef> = ws.queries.iter().map(|q| (q.id.as_str(), q)).collect();
    let mut upstream_closures = HashMap::new();
    let mut upstream_key_maps = HashMap::new();
    for root in upstream_roots {
        let mut visited = HashSet::new();
        let mut stack = vec![root.clone()];
        while let Some(id) = stack.pop() {
            if !visited.insert(id.clone()) { continue; }
            if let Some(deps) = forward.get(id.as_str()) {
                stack.extend(deps.iter().cloned());
            }
        }
        let mut applied: Vec<String> = visited.iter()
            .filter_map(|id| by_id.get(id.as_str()))
            .flat_map(|q| q.steps.iter().filter_map(applied_map_id))
            .filter(|id| !id.is_empty())
            .collect::<HashSet<_>>().into_iter().collect();
        applied.sort();
        upstream_key_maps.insert(root.clone(), applied);
        let mut closure: Vec<String> = visited.into_iter().collect();
        closure.sort();
        upstream_closures.insert(root.clone(), closure);
    }
    let mut basis = HashMap::new();
    for root in basis_roots {
        if basis.contains_key(root) { continue; }
        basis.insert(root.clone(), match basis_query_fingerprints(ws, root) {
            Ok(GraphBasisEvidence { defs, maps }) => GraphBasisResult::Ok { defs, maps },
            Err(error) => GraphBasisResult::Error { error },
        });
    }
    let mut unresolved: Vec<String> = unresolved.into_iter().collect();
    unresolved.sort();
    GraphProjection { queries, unresolved, reverse_closures, upstream_closures, edges, upstream_key_maps, basis }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{QueryDef, TransformationStep};
    fn query(id: &str, deps: Vec<&str>) -> QueryDef {
        QueryDef {
            id: id.into(), name: id.into(),
            steps: if deps.is_empty() { vec![] } else { vec![TransformationStep::Append {
                other_query_ids: deps.into_iter().map(Into::into).collect(),
            }] }, execution: Default::default(),
        }
    }
    #[test]
    fn incomplete_and_cyclic_drafts_do_not_block_projection() {
        let ws = Workspace { queries: vec![query("a", vec!["b", "missing"]),
            query("b", vec!["a"])], focus_query_id: "a".into(), key_maps: vec![] };
        let g = project_graph(&ws, true, &["a".into()]);
        assert_eq!(g.unresolved, vec!["missing"]);
        assert_eq!(g.reverse_closures["a"], vec!["a", "b"]);
        assert_eq!(g.queries[0].upstream, vec!["b", "missing"]);
    }

    #[test]
    fn reverse_closure_covers_fan_in_and_downstream_traversal() {
        // leaf → mid → {fan_a, fan_b} → sink
        let ws = Workspace {
            queries: vec![
                query("leaf", vec![]),
                query("mid", vec!["leaf"]),
                query("fan_a", vec!["mid"]),
                query("fan_b", vec!["mid"]),
                query("sink", vec!["fan_a", "fan_b"]),
            ],
            focus_query_id: "sink".into(),
            key_maps: vec![],
        };
        let g = project_graph(
            &ws,
            true,
            &["leaf".into(), "fan_a".into()],
        );
        let from_leaf = &g.reverse_closures["leaf"];
        assert!(from_leaf.contains(&"leaf".into()));
        assert!(from_leaf.contains(&"mid".into()));
        assert!(from_leaf.contains(&"fan_a".into()));
        assert!(from_leaf.contains(&"fan_b".into()));
        assert!(from_leaf.contains(&"sink".into()));
        assert_eq!(from_leaf.len(), 5);
        let from_fan = &g.reverse_closures["fan_a"];
        assert_eq!(from_fan, &vec!["fan_a".to_string(), "sink".to_string()]);
    }
    #[test]
    fn deep_chain_uses_iterative_traversal() {
        let queries = (0..12000).map(|i| QueryDef {
            id: i.to_string(), name: i.to_string(),
            steps: if i == 11999 { vec![] } else { vec![TransformationStep::FromQuery {
                query_id: (i + 1).to_string().into(),
            }] }, execution: Default::default(),
        }).collect();
        let ws = Workspace { queries, focus_query_id: "0".into(), key_maps: vec![] };
        let g = project_graph_with_roots(&ws, true, &["11999".into()], &["0".into()]);
        assert_eq!(g.queries.len(), 12000);
        assert_eq!(g.upstream_closures["0"].len(), 12000);
        assert_eq!(g.reverse_closures["11999"].len(), 12000);
    }

    #[test]
    fn forward_scope_preserves_missing_and_cycles() {
        let ws = Workspace { queries: vec![query("a", vec!["b", "missing"]),
            query("b", vec!["a"]), query("other", vec![])],
            focus_query_id: "a".into(), key_maps: vec![] };
        let g = project_graph_with_roots(&ws, true, &[], &["a".into()]);
        assert_eq!(g.upstream_closures["a"], vec!["a", "b", "missing"]);
        assert_eq!(g.queries.len(), 3);
    }

    // ---- Phase 1c: edges + basis evidence ----
    use crate::model::{KeyMapDef, KeyMapEntry, KeyMapStorage};

    fn q_steps(id: &str, steps: Vec<TransformationStep>) -> QueryDef {
        QueryDef { id: id.into(), name: id.into(), steps, execution: Default::default() }
    }
    fn apply(map: &str) -> TransformationStep {
        serde_json::from_value(serde_json::json!({
            "type": "ApplyKeyMap",
            "payload": { "map_id": map, "fact_column": "k", "map_column": "to" },
        })).unwrap_or_else(|e| panic!("ApplyKeyMap fixture: {e}"))
    }
    fn ws_of(queries: Vec<QueryDef>, key_maps: Vec<KeyMapDef>) -> Workspace {
        Workspace { queries, focus_query_id: String::new(), key_maps }
    }

    #[test]
    fn edges_preserve_document_order_kind_and_step_index() {
        let mut km = KeyMapDef::new("km_q", "km_q");
        km.storage = KeyMapStorage::Query { query_id: "lookup".into() };
        let ws = ws_of(vec![
            q_steps("a", vec![
                TransformationStep::FromQuery { query_id: "b".into() },
                TransformationStep::SqlModel { raw_sql: "select * from {{query:c}} join {{query:d}}".into() },
                apply("km_q"),
                TransformationStep::Append { other_query_ids: vec!["e".into(), "b".into()] },
            ]),
            q_steps("b", vec![]), q_steps("c", vec![]), q_steps("d", vec![]),
            q_steps("e", vec![]), q_steps("lookup", vec![]),
        ], vec![km]);
        let g = project_graph(&ws, true, &[]);
        let got: Vec<_> = g.edges.iter().map(|e| (e.step_index, e.kind, e.to_id.as_str())).collect();
        assert_eq!(got, vec![
            (0, GraphEdgeKind::FromQuery, "b"), (1, GraphEdgeKind::SqlPlaceholder, "c"),
            (1, GraphEdgeKind::SqlPlaceholder, "d"), (2, GraphEdgeKind::QueryMap, "lookup"),
            (3, GraphEdgeKind::Append, "e"), (3, GraphEdgeKind::Append, "b"),
        ]);
        // Per-query upstream is still deduplicated; edges are not.
        assert_eq!(g.queries[0].upstream, vec!["b", "c", "d", "lookup", "e"]);
        let no_maps = project_graph(&ws, false, &[]);
        assert!(no_maps.edges.iter().all(|e| e.kind != GraphEdgeKind::QueryMap));
        let json = serde_json::to_value(&g.edges[0]).unwrap();
        assert_eq!(json["fromQueryId"], "a");
        assert_eq!(json["kind"], "fromQuery");
    }

    #[test]
    fn upstream_key_maps_follow_closure_including_seed_maps() {
        let ws = ws_of(vec![
            q_steps("fact", vec![TransformationStep::FromQuery { query_id: "mid".into() }, apply("m1")]),
            q_steps("mid", vec![apply("m2")]), q_steps("other", vec![apply("m3")]),
        ], vec![KeyMapDef::new("m1", "m1"), KeyMapDef::new("m2", "m2"), KeyMapDef::new("m3", "m3")]);
        let g = project_graph_with_roots(&ws, true, &[], &["fact".into()]);
        assert_eq!(g.upstream_key_maps["fact"], vec!["m1", "m2"]);
    }

    #[test]
    fn basis_success_covers_upstream_and_applied_maps() {
        let mut seed = KeyMapDef::new("m_seed", "m_seed");
        seed.entries = vec![KeyMapEntry::pair("a", "1")];
        let ws = ws_of(vec![
            q_steps("root", vec![TransformationStep::FromQuery { query_id: "up".into() }, apply("m_seed")]),
            q_steps("up", vec![]), q_steps("unrelated", vec![]),
        ], vec![seed.clone()]);
        let g = project_graph_with_basis(&ws, true, &[], &[], &["root".into()]);
        let GraphBasisResult::Ok { defs, maps } = &g.basis["root"] else { panic!("{:?}", g.basis["root"]) };
        assert_eq!(defs.keys().cloned().collect::<std::collections::BTreeSet<_>>(),
            ["root", "up"].iter().map(|s| s.to_string()).collect());
        assert_eq!(maps["m_seed"], key_map_definition_fingerprint(&seed));
        // Only requested roots are computed.
        assert_eq!(g.basis.len(), 1);
        // Seed content changes the basis; a query-backed map's content cannot.
        let mut seed2 = seed.clone();
        seed2.entries.push(KeyMapEntry::pair("b", "2"));
        assert_ne!(key_map_definition_fingerprint(&seed), key_map_definition_fingerprint(&seed2));
        let mut qm = KeyMapDef::new("qm", "qm");
        qm.storage = KeyMapStorage::Query { query_id: "up".into() };
        let mut qm2 = qm.clone();
        qm2.entries = vec![KeyMapEntry::pair("x", "y")];
        assert_eq!(key_map_definition_fingerprint(&qm), key_map_definition_fingerprint(&qm2));
    }

    #[test]
    fn basis_follows_query_backed_maps() {
        let mut qm = KeyMapDef::new("qm", "qm");
        qm.storage = KeyMapStorage::Query { query_id: "lookup".into() };
        let ws = ws_of(vec![q_steps("root", vec![apply("qm")]), q_steps("lookup", vec![])], vec![qm]);
        let ev = basis_query_fingerprints(&ws, "root").unwrap();
        assert!(ev.defs.contains_key("lookup") && ev.maps.contains_key("qm"));
    }

    #[test]
    fn basis_refuses_xref_missing_and_unknown_map() {
        let ws = ws_of(vec![
            q_steps("x", vec![TransformationStep::FromQuery {
                query_id: serde_json::from_value(serde_json::json!({
                    "scope": "reference", "reference_id": "r", "kind": "query", "id": "q" })).unwrap() }]),
            q_steps("m", vec![TransformationStep::FromQuery { query_id: "gone".into() }]),
            q_steps("k", vec![apply("nope")]),
            q_steps("blank", vec![TransformationStep::FromQuery { query_id: "".into() }]),
            q_steps("cycle_a", vec![TransformationStep::FromQuery { query_id: "cycle_b".into() }]),
            q_steps("cycle_b", vec![TransformationStep::FromQuery { query_id: "cycle_a".into() }]),
        ], vec![]);
        assert!(basis_query_fingerprints(&ws, "x").unwrap_err().contains("External upstream"));
        assert!(basis_query_fingerprints(&ws, "m").unwrap_err().contains("“gone” is missing"));
        assert!(basis_query_fingerprints(&ws, "k").unwrap_err().contains("Applied Mapping “nope” is missing"));
        assert_eq!(basis_query_fingerprints(&ws, "absent").unwrap_err(), "Query “absent” is missing.");
        assert!(basis_query_fingerprints(&ws, "blank").unwrap_err().contains("“” is missing"));
        assert_eq!(basis_query_fingerprints(&ws, "cycle_a").unwrap().defs.len(), 2);
        let g = project_graph_with_basis(&ws, true, &[], &[], &["x".into(), "cycle_a".into()]);
        assert!(matches!(g.basis["x"], GraphBasisResult::Error { .. }));
        let json = serde_json::to_value(&g.basis["x"]).unwrap();
        assert_eq!(json["status"], "error");
    }
}
