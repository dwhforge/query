use crate::model::{KeyMapStorage, TransformationStep, Workspace};
use std::collections::{HashMap, HashSet, VecDeque};

/// Query ids that `query_id` depends on via Join/Append/SqlModel/`{{query:}}`.
pub fn direct_deps(steps: &[TransformationStep]) -> Result<Vec<String>, String> {
    direct_deps_ex(steps, None)
}

/// Like [`direct_deps`], plus ApplyKeyMap → query-backed KeyMap `query_id` ([ADR-0036]).
pub fn direct_deps_ex(
    steps: &[TransformationStep],
    key_maps: Option<&[crate::model::KeyMapDef]>,
) -> Result<Vec<String>, String> {
    let mut deps = Vec::new();
    for step in steps {
        match step {
            TransformationStep::FromQuery { query_id } => {
                deps.push(query_id.compiler_id()?.to_string());
            }
            TransformationStep::Join { right_query_id, .. } => {
                deps.push(right_query_id.compiler_id()?.to_string());
            }
            TransformationStep::Append { other_query_ids } => {
                for id in other_query_ids {
                    deps.push(id.compiler_id()?.to_string());
                }
            }
            TransformationStep::SqlModel { raw_sql }
            | TransformationStep::CustomSql { raw_sql } => {
                // {{query:id}} — external {{xref:…}} is rewritten before compile.
                for cap in extract_query_placeholders(raw_sql) {
                    deps.push(cap);
                }
            }
            TransformationStep::ApplyKeyMap { map_id, .. } => {
                if let Some(maps) = key_maps {
                    let Ok(mid) = map_id.compiler_id() else {
                        continue;
                    };
                    if let Some(km) = maps.iter().find(|m| m.id == mid) {
                        if let KeyMapStorage::Query { query_id } = &km.storage {
                            let q = query_id.trim();
                            if !q.is_empty() {
                                deps.push(q.to_string());
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    deps.sort();
    deps.dedup();
    Ok(deps)
}

pub fn extract_query_placeholders_pub(raw: &str) -> Vec<String> {
    extract_query_placeholders(raw)
}

fn extract_query_placeholders(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = raw;
    while let Some(start) = rest.find("{{query:") {
        rest = &rest[start + "{{query:".len()..];
        if let Some(end) = rest.find("}}") {
            let id = rest[..end].trim();
            if !id.is_empty() {
                out.push(id.to_string());
            }
            rest = &rest[end + 2..];
        } else {
            break;
        }
    }
    out
}

pub fn sanitize_id(id: &str) -> String {
    let s: String = id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if s.is_empty() {
        "q".into()
    } else if s.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        format!("q_{s}")
    } else {
        s
    }
}

pub fn cte_name(query_id: &str, step_idx: usize) -> String {
    format!("q_{}_s{}", sanitize_id(query_id), step_idx)
}

/// Collect the dependency graph for the supplied roots. Only visited queries are
/// validated: an unrelated broken draft must not prevent focused compilation.
fn dependency_closure(
    workspace: &Workspace,
    roots: impl IntoIterator<Item = String>,
) -> Result<HashMap<String, Vec<String>>, String> {
    // Preserve Workspace::query's first-match semantics; ID uniqueness is a
    // document validation concern, not part of the focused graph traversal.
    let mut queries = HashMap::new();
    for q in &workspace.queries {
        queries.entry(q.id.as_str()).or_insert(q);
    }
    let mut graph = HashMap::new();
    let mut stack: Vec<String> = roots.into_iter().collect();
    while let Some(id) = stack.pop() {
        if graph.contains_key(&id) {
            continue;
        }
        let q = queries.get(id.as_str())
            .ok_or_else(|| format!("query '{id}' not found in workspace"))?;
        let deps = direct_deps_ex(&q.steps, Some(&workspace.key_maps))?;
        for dep in &deps {
            if !queries.contains_key(dep.as_str()) {
                return Err(format!("query '{id}' references unknown query '{dep}'"));
            }
            if dep == &id {
                return Err(format!("query '{id}' cannot depend on itself"));
            }
        }
        stack.extend(deps.iter().cloned());
        graph.insert(id, deps);
    }
    Ok(graph)
}

/// All query ids reachable as dependencies of `root_id` (including itself).
pub fn reachable_from(workspace: &Workspace, root_id: &str) -> Result<HashSet<String>, String> {
    Ok(dependency_closure(workspace, [root_id.to_string()])?.into_keys().collect())
}

/// Topological order of **all** query ids. Error on unknown deps or cycles.
pub fn topo_queries(workspace: &Workspace) -> Result<Vec<String>, String> {
    if workspace.query(&workspace.focus_query_id).is_none() {
        return Err(format!(
            "focus_query_id '{}' not found in workspace",
            workspace.focus_query_id
        ));
    }
    topo_order(dependency_closure(workspace, workspace.queries.iter().map(|q| q.id.clone()))?)
}

/// Topological order of `root_id` and its transitive deps only.
/// Preview/compile of one query must not fail because an unrelated query is empty/broken.
pub fn topo_queries_from(workspace: &Workspace, root_id: &str) -> Result<Vec<String>, String> {
    topo_order(dependency_closure(workspace, [root_id.to_string()])?)
}

fn topo_order(graph: HashMap<String, Vec<String>>) -> Result<Vec<String>, String> {
    let mut indegree = HashMap::new();
    let mut adj: HashMap<String, Vec<String>> = HashMap::new();
    for (id, deps) in graph {
        indegree.insert(id.clone(), deps.len());
        for dep in deps {
            adj.entry(dep).or_default().push(id.clone());
        }
    }
    let count = indegree.len();

    let mut queue: VecDeque<String> = indegree
        .iter()
        .filter(|(_, d)| **d == 0)
        .map(|(id, _)| id.clone())
        .collect();
    queue.make_contiguous().sort(); // deterministic

    let mut order = Vec::new();
    while let Some(id) = queue.pop_front() {
        order.push(id.clone());
        if let Some(children) = adj.get(&id) {
            let mut children = children.clone();
            children.sort();
            for child in children {
                if let Some(d) = indegree.get_mut(&child) {
                    *d -= 1;
                    if *d == 0 {
                        queue.push_back(child);
                    }
                }
            }
        }
    }

    if order.len() != count {
        return Err("cycle detected in query dependencies".into());
    }
    Ok(order)
}

/// Step that forces a real recompute (not a thin source read / projection).
///
/// Cheap: Load*, FromQuery, Filter, Select, Rename, Sort, Limit, NormalizeKey, ApplyKeyMap.
/// Expensive: GroupBy, Join, Append, SqlModel, CustomSql, DeriveColumn.
pub fn step_is_derived_expensive(step: &TransformationStep) -> bool {
    matches!(
        step,
        TransformationStep::GroupBy { .. }
            | TransformationStep::Join { .. }
            | TransformationStep::Append { .. }
            | TransformationStep::SqlModel { .. }
            | TransformationStep::CustomSql { .. }
            | TransformationStep::DeriveColumn { .. }
    )
}

pub fn steps_are_derived_expensive(steps: &[TransformationStep]) -> bool {
    steps.iter().any(step_is_derived_expensive)
}

/// True if `query_id` or any transitive dep contains an expensive step.
pub fn query_closure_is_expensive(
    workspace: &Workspace,
    query_id: &str,
) -> Result<bool, String> {
    let need = reachable_from(workspace, query_id)?;
    for id in need {
        let q = workspace
            .query(&id)
            .ok_or_else(|| format!("missing query {id}"))?;
        if steps_are_derived_expensive(&q.steps) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Left input of a Join: host steps before the Join + deps those steps reference.
pub fn join_left_input_is_expensive(
    workspace: &Workspace,
    host_query_id: &str,
    join_step_index: usize,
) -> Result<bool, String> {
    let host = workspace
        .query(host_query_id)
        .ok_or_else(|| format!("missing host query '{host_query_id}'"))?;
    if join_step_index > host.steps.len() {
        return Err(format!(
            "join_step_index {join_step_index} out of range for '{host_query_id}'"
        ));
    }
    let prefix = &host.steps[..join_step_index];
    if steps_are_derived_expensive(prefix) {
        return Ok(true);
    }
    for dep in direct_deps_ex(prefix, Some(&workspace.key_maps))? {
        if query_closure_is_expensive(workspace, &dep)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Right input of a Join: the right query and its full closure.
pub fn join_right_input_is_expensive(
    workspace: &Workspace,
    right_query_id: &str,
) -> Result<bool, String> {
    query_closure_is_expensive(workspace, right_query_id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{JoinType, QueryDef, TransformationStep};

    fn query(id: &str, steps: Vec<TransformationStep>) -> QueryDef {
        QueryDef { id: id.into(), name: id.into(), steps, execution: Default::default() }
    }

    fn from(id: &str) -> TransformationStep {
        TransformationStep::FromQuery { query_id: id.into() }
    }

    #[test]
    fn focused_graph_ignores_unrelated_invalid_queries() {
        let ws = Workspace {
            queries: vec![
                query("root", vec![from("a"), from("b"), from("a")]),
                query("b", vec![from("shared")]),
                query("a", vec![from("shared")]),
                query("shared", vec![]),
                query("broken", vec![from("missing")]),
            ],
            focus_query_id: "root".into(),
            key_maps: vec![],
        };
        assert_eq!(topo_queries_from(&ws, "root").unwrap(), vec!["shared", "a", "b", "root"]);
        assert_eq!(reachable_from(&ws, "root").unwrap().len(), 4);
        assert!(topo_queries(&ws).unwrap_err().contains("unknown query 'missing'"));
        assert!(topo_queries_from(&ws, "broken").is_err());
    }

    #[test]
    fn focused_graph_rejects_cycles_and_self_dependencies() {
        let ws = Workspace {
            queries: vec![query("a", vec![from("b")]), query("b", vec![from("a")]),
                query("self", vec![from("self")])],
            focus_query_id: "a".into(),
            key_maps: vec![],
        };
        assert_eq!(topo_queries_from(&ws, "a").unwrap_err(), "cycle detected in query dependencies");
        assert!(topo_queries_from(&ws, "self").unwrap_err().contains("cannot depend on itself"));
        assert!(topo_queries_from(&ws, "absent").is_err());
    }

    #[test]
    fn join_left_expense_includes_query_backed_mapping() {
        let mut map = crate::model::KeyMapDef::new("qm", "Mapping");
        map.storage = KeyMapStorage::Query { query_id: "lookup".into() };
        let apply = TransformationStep::ApplyKeyMap {
            columns: vec![], output_bindings: vec![], as_of_column: None,
            map_id: "qm".into(), entries: vec![],
        };
        let ws = Workspace {
            queries: vec![
                query("fact", vec![apply]),
                query("lookup", vec![TransformationStep::CustomSql { raw_sql: "select 1".into() }]),
            ],
            focus_query_id: "fact".into(),
            key_maps: vec![map],
        };
        assert_eq!(topo_queries_from(&ws, "fact").unwrap(), vec!["lookup", "fact"]);
        assert!(join_left_input_is_expensive(&ws, "fact", 1).unwrap());
    }

    #[test]
    fn topo_join_dependency() {
        let ws = Workspace {
            queries: vec![
                QueryDef {
                    id: "orders".into(),
                    name: "orders".into(),
                    steps: vec![TransformationStep::LoadCsv { path: "o.csv".into(), path_kind: Default::default() }],
                 execution: Default::default(),
},
                QueryDef {
                    id: "joined".into(),
                    name: "joined".into(),
                    steps: vec![
                        TransformationStep::LoadCsv { path: "c.csv".into(), path_kind: Default::default() },
                        TransformationStep::Join {
                            right_query_id: "orders".into(),
                            join_type: JoinType::Inner,
                            left_on: vec!["id".into()],
                            right_on: vec!["id".into()],
                        },
                    ],
                 execution: Default::default(),
},
            ],
            focus_query_id: "joined".into(),
            key_maps: vec![],
        };
        let order = topo_queries(&ws).unwrap();
        assert!(
            order.iter().position(|x| x == "orders").unwrap()
                < order.iter().position(|x| x == "joined").unwrap()
        );
        assert!(!join_left_input_is_expensive(&ws, "joined", 1).unwrap());
        assert!(!join_right_input_is_expensive(&ws, "orders").unwrap());
    }

    #[test]
    fn expensive_right_via_groupby() {
        let ws = Workspace {
            queries: vec![
                QueryDef {
                    id: "batches".into(),
                    name: "batches".into(),
                    steps: vec![TransformationStep::LoadParquet {
                        path: "b.parquet".into(), path_kind: Default::default(),
                        connection_id: None,
                    }],
                    execution: Default::default(),
                },
                QueryDef {
                    id: "batch_cost".into(),
                    name: "batch_cost".into(),
                    steps: vec![
                        TransformationStep::FromQuery {
                            query_id: "batches".into(),
                        },
                        TransformationStep::GroupBy {
                            dimensions: vec!["batch_id".into()],
                            aggregates: vec!["sum(kg) as total".into()],
                        },
                        TransformationStep::DeriveColumn {
                            name: "unit_cost".into(),
                            expression: "1.0".into(),
                            mode: Default::default(),
                            op: None,
                            sql_dialect: None,
                        },
                    ],
                    execution: Default::default(),
                },
                QueryDef {
                    id: "costed".into(),
                    name: "costed".into(),
                    steps: vec![
                        TransformationStep::LoadParquet {
                            path: "a.parquet".into(), path_kind: Default::default(),
                            connection_id: None,
                        },
                        TransformationStep::Join {
                            right_query_id: "batch_cost".into(),
                            join_type: JoinType::Left,
                            left_on: vec!["batch_id".into()],
                            right_on: vec!["batch_id".into()],
                        },
                    ],
                    execution: Default::default(),
                },
            ],
            focus_query_id: "costed".into(),
            key_maps: vec![],
        };
        assert!(!join_left_input_is_expensive(&ws, "costed", 1).unwrap());
        assert!(join_right_input_is_expensive(&ws, "batch_cost").unwrap());
    }
}
