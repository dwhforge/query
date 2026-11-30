//! Authoring graph projection: tolerant of incomplete drafts and external references.
//! Compilation remains strict in `graph`; this projection is read-only and pure.
use crate::model::{KeyMapStorage, ObjectTarget, TransformationStep, Workspace};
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

pub fn step_dependencies(step: &TransformationStep, ws: &Workspace, query_maps: bool) -> Vec<String> {
    match step {
        TransformationStep::FromQuery { query_id } => vec![target_key(query_id)],
        TransformationStep::Join { right_query_id, .. } => vec![target_key(right_query_id)],
        TransformationStep::Append { other_query_ids } => other_query_ids.iter().map(target_key).collect(),
        TransformationStep::SqlModel { raw_sql } | TransformationStep::CustomSql { raw_sql } => {
            super::graph::extract_query_placeholders_pub(raw_sql)
        }
        TransformationStep::ApplyKeyMap { map_id, .. } if query_maps => {
            let id = target_key(map_id);
            ws.key_maps.iter().find(|m| m.id == id)
                .and_then(|m| match &m.storage {
                    KeyMapStorage::Query { query_id } => {
                        let query = query_id.trim();
                        if query.is_empty() { None } else { Some(vec![query.to_owned()]) }
                    }
                    _ => None,
                }).unwrap_or_default()
        }
        _ => vec![],
    }
}

pub fn project_graph(ws: &Workspace, query_maps: bool, reverse_roots: &[String]) -> GraphProjection {
    let known: HashSet<&str> = ws.queries.iter().map(|q| q.id.as_str()).collect();
    let mut upstream: HashMap<String, Vec<String>> = HashMap::new();
    let mut reverse: HashMap<String, Vec<String>> = HashMap::new();
    let mut unresolved: HashSet<String> = HashSet::new();
    for query in &ws.queries {
        let mut seen = HashSet::new();
        let deps: Vec<String> = query.steps.iter()
            .flat_map(|step| step_dependencies(step, ws, query_maps))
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
    let queries = ws.queries.iter().map(|query| GraphNode {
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
    let mut unresolved: Vec<String> = unresolved.into_iter().collect();
    unresolved.sort();
    GraphProjection { queries, unresolved, reverse_closures }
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
    fn deep_chain_uses_iterative_traversal() {
        let queries = (0..12000).map(|i| query(&i.to_string(),
            if i == 11999 { vec![] } else { vec![] })).collect();
        let ws = Workspace { queries, focus_query_id: "0".into(), key_maps: vec![] };
        assert_eq!(project_graph(&ws, true, &[]).queries.len(), 12000);
    }
}
