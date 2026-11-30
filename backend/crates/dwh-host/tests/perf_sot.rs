//! Rust SoT performance measurement (ADR-0056). Measurement only — no caching, no budgets.
//!
//! Measures `graph_project`, `query_edit` and schema-basis evidence on synthetic workspaces
//! (chain + fan-in) of 100 / 1000 / 10000 queries, at three layers:
//!   * `compute`  — typed domain call only (`project_graph_with_basis` / `query_edit`)
//!   * `dispatch` — `HostState::dispatch(cmd, Value)` (serde decode + compute + serde encode to Value)
//!   * `wire`     — request bytes -> `serde_json::from_str` -> dispatch -> `to_string` response
//!                  (what one cohesive JSON-RPC command costs inside the Host, excluding
//!                  socket/IPC and TS-side JSON.stringify/parse)
//!
//! Run (release strongly recommended; numbers from debug builds are meaningless):
//!   cargo test -p dwh-host --release --test perf_sot -- --ignored --nocapture --test-threads=1
//! Env: DWH_PERF_SIZES="100,1000,10000"  DWH_PERF_RUNS=21  DWH_PERF_OUT=/path/out.json
use dwh_host::HostState;
use dwh_pipeline::graph_authoring::project_graph_with_basis;
use dwh_pipeline::{query_edit, QueryEditArgs};
use serde_json::{json, Value};
use std::time::Instant;

#[derive(Clone, Copy, Debug)]
enum Shape {
    Chain,
    FanIn,
    /// Same graph as `FanIn` but the Sources catalog is already synced (realistic saved project).
    FanInSynced,
}

impl Shape {
    fn name(self) -> &'static str {
        match self {
            Shape::Chain => "chain",
            Shape::FanIn => "fanin",
            Shape::FanInSynced => "fanin-synced",
        }
    }
}

fn csv(id: &str) -> Value {
    json!({ "id": id, "name": id, "steps": [
        { "type": "LoadCsv", "payload": { "path": format!("/data/{id}.csv") } } ] })
}

/// chain: q0 -> q1 -> ... -> q{n-1}(LoadCsv). fanin: hub <- leaf_0 (From) + Append(leaf_1..leaf_{n-2}).
fn queries(shape: Shape, n: usize) -> Vec<Value> {
    match shape {
        Shape::Chain => (0..n)
            .map(|i| {
                if i + 1 == n {
                    csv(&format!("q{i}"))
                } else {
                    json!({ "id": format!("q{i}"), "name": format!("q{i}"), "steps": [
                        { "type": "FromQuery", "payload": { "query_id": format!("q{}", i + 1) } } ] })
                }
            })
            .collect(),
        Shape::FanIn | Shape::FanInSynced => {
            let mut qs = vec![json!({ "id": "hub", "name": "hub", "steps": [
                { "type": "FromQuery", "payload": { "query_id": "leaf0" } },
                { "type": "Append", "payload": { "other_query_ids":
                    (1..n.saturating_sub(1)).map(|i| format!("leaf{i}")).collect::<Vec<_>>() } },
            ] })];
            qs.extend((0..n - 1).map(|i| csv(&format!("leaf{i}"))));
            qs
        }
    }
}

fn root_id(shape: Shape) -> &'static str {
    match shape {
        Shape::Chain => "q0",
        Shape::FanIn | Shape::FanInSynced => "hub",
    }
}

fn deepest_leaf(shape: Shape, n: usize) -> String {
    match shape {
        Shape::Chain => format!("q{}", n - 1),
        Shape::FanIn | Shape::FanInSynced => format!("leaf{}", n - 2),
    }
}

fn workspace(shape: Shape, n: usize) -> Value {
    json!({ "queries": queries(shape, n), "focus_query_id": root_id(shape), "key_maps": [] })
}

fn project(shape: Shape, n: usize) -> Value {
    let mut p = json!({ "format_version": 6, "id": "perf", "name": "perf", "project_uid": "perf-uid",
        "workspace": workspace(shape, n) });
    if matches!(shape, Shape::FanInSynced) {
        // Pre-sync the Sources catalog with the same Rust routine query_edit uses, so edits measure
        // steady-state cost rather than first-sync cost.
        let qs: Vec<dwh_pipeline::QueryDef> = serde_json::from_value(p["workspace"]["queries"].clone()).unwrap();
        let sources = dwh_pipeline::query_edit::sync_sources_from_queries(&[], &qs);
        p["sources"] = serde_json::to_value(sources).unwrap();
    }
    p
}

fn graph_args(shape: Shape, n: usize, full: bool) -> Value {
    let mut a = json!({ "workspace": workspace(shape, n), "includeQueryMaps": true });
    if full {
        a["reverseRoots"] = json!([deepest_leaf(shape, n)]);
        a["upstreamRoots"] = json!([root_id(shape)]);
        a["basisRoots"] = json!([root_id(shape)]);
    }
    a
}

/// (label, args) sample `query_edit` ops. All target an existing mid/leaf node.
fn edit_ops(shape: Shape, n: usize) -> Vec<(&'static str, Value)> {
    let leaf = deepest_leaf(shape, n);
    let (target, right) = match shape {
        Shape::Chain => (format!("q{}", n / 2), leaf.clone()),
        Shape::FanIn | Shape::FanInSynced => ("leaf1".to_string(), "leaf2".to_string()),
    };
    let p = project(shape, n);
    vec![
        ("applyJoin", json!({ "project": p, "op": { "op": "applyJoin", "queryId": target, "right": right,
            "pairs": [{ "left": "id", "right": "id" }] } })),
        ("appendStep", json!({ "project": p, "op": { "op": "appendStep", "queryId": right,
            "step": { "type": "FromQuery", "payload": { "query_id": target } } } })),
        ("revision", json!({ "project": p, "op": { "op": "revision", "queryId": target } })),
        ("prepareRemove", json!({ "project": p, "op": { "op": "prepareRemove", "queryId": leaf } })),
    ]
}

#[derive(Clone, Debug)]
struct Stats {
    p50_ms: f64,
    p95_ms: f64,
    min_ms: f64,
    max_ms: f64,
    runs: usize,
}

fn stats(mut ms: Vec<f64>) -> Stats {
    ms.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let n = ms.len();
    let pick = |q: f64| ms[(((q * n as f64).ceil() as usize).max(1) - 1).min(n - 1)];
    Stats { p50_ms: pick(0.50), p95_ms: pick(0.95), min_ms: ms[0], max_ms: ms[n - 1], runs: n }
}

fn bench<F: FnMut() -> usize>(runs: usize, mut f: F) -> (Stats, usize) {
    let _ = f(); // warm-up (allocator / page faults), discarded
    let mut out_len = 0;
    let ms = (0..runs)
        .map(|_| {
            let t = Instant::now();
            out_len = f();
            t.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    (stats(ms), out_len)
}

fn stats_json(s: &Stats) -> Value {
    json!({ "p50_ms": s.p50_ms, "p95_ms": s.p95_ms, "min_ms": s.min_ms, "max_ms": s.max_ms, "runs": s.runs })
}

fn measure_graph(host: &HostState, shape: Shape, n: usize, full: bool, runs: usize) -> Value {
    let args = graph_args(shape, n, full);
    let req_bytes = serde_json::to_string(&args).unwrap();
    let typed: dwh_host::GraphProjectArgs = serde_json::from_value(args.clone()).unwrap();

    let (compute, _) = bench(runs, || {
        let g = project_graph_with_basis(
            &typed.workspace, typed.include_query_maps, &typed.reverse_roots, &typed.upstream_roots,
            &typed.basis_roots,
        );
        g.queries.len()
    });
    let (dispatch, _) = bench(runs, || {
        let a = args.clone();
        host.dispatch("graph_project", a).map(|v| v.as_object().map_or(0, |o| o.len())).unwrap_or(0)
    });
    let (wire, resp_len) = bench(runs, || {
        let v: Value = serde_json::from_str(&req_bytes).unwrap();
        let out = host.dispatch("graph_project", v).unwrap_or_else(|e| panic!("graph_project: {e:?}"));
        serde_json::to_string(&out).unwrap().len()
    });
    // Sanity: the projection is what we think it is.
    let out = host.dispatch("graph_project", args).unwrap();
    assert_eq!(out["queries"].as_array().unwrap().len(), n);
    if full {
        assert_eq!(out["basis"][root_id(shape)]["status"], "ok", "basis must succeed on synthetic graph");
        assert_eq!(out["upstreamClosures"][root_id(shape)].as_array().unwrap().len(), n);
    }
    json!({
        "command": "graph_project", "shape": shape.name(), "queries": n,
        "variant": if full { "full(reverse+upstream+basis)" } else { "topology-only" },
        "request_bytes": req_bytes.len(), "response_bytes": resp_len,
        "compute": stats_json(&compute), "dispatch": stats_json(&dispatch), "wire": stats_json(&wire),
    })
}

fn measure_edit(host: &HostState, shape: Shape, n: usize, runs: usize) -> Vec<Value> {
    edit_ops(shape, n)
        .into_iter()
        .map(|(label, args)| {
            let req_bytes = serde_json::to_string(&args).unwrap();
            let typed: QueryEditArgs = serde_json::from_value(args.clone()).unwrap();
            let (compute, _) = bench(runs, || {
                // Domain takes the project by value (wire semantics); clone is part of the call cost.
                let r = query_edit(typed.clone());
                let r = match r { dwh_pipeline::QueryEditResponse::Edit(e) => e, _ => return 1 };
                std::hint::black_box(&r).is_ok() as usize
            });
            let (dispatch, _) = bench(runs, || {
                let a = args.clone();
                host.dispatch("query_edit", a).map(|_| 1).unwrap_or(0)
            });
            let (wire, resp_len) = bench(runs, || {
                let v: Value = serde_json::from_str(&req_bytes).unwrap();
                let out = host.dispatch("query_edit", v).unwrap_or_else(|e| panic!("query_edit {label}: {e:?}"));
                serde_json::to_string(&out).unwrap().len()
            });
            let probe = host.dispatch("query_edit", args).unwrap();
            let outcome = match probe["kind"].as_str().unwrap() {
                "edit" => format!("edit ok={}", probe["ok"]),
                k => k.to_string(),
            };
            json!({
                "command": "query_edit", "op": label, "shape": shape.name(), "queries": n,
                "outcome": outcome, "request_bytes": req_bytes.len(), "response_bytes": resp_len,
                "compute": stats_json(&compute), "dispatch": stats_json(&dispatch), "wire": stats_json(&wire),
            })
        })
        .collect()
}

fn sizes() -> Vec<usize> {
    std::env::var("DWH_PERF_SIZES").ok()
        .map(|s| s.split(',').filter_map(|x| x.trim().parse().ok()).collect())
        .unwrap_or_else(|| vec![100, 1000, 10000])
}

fn runs_for(n: usize) -> usize {
    let base: usize = std::env::var("DWH_PERF_RUNS").ok().and_then(|s| s.parse().ok()).unwrap_or(21);
    if n >= 10000 { base.min(11) } else { base }
}

fn print_row(r: &Value) {
    let w = &r["wire"];
    let d = &r["dispatch"];
    let c = &r["compute"];
    println!(
        "PERF {:<10} {:<5} n={:<6} {:<14} req={:>10}B resp={:>10}B compute p50/p95={:>9.3}/{:>9.3}ms dispatch p50/p95={:>9.3}/{:>9.3}ms wire p50/p95={:>9.3}/{:>9.3}ms",
        r["command"].as_str().unwrap(),
        r["shape"].as_str().unwrap(),
        r["queries"],
        r.get("op").or_else(|| r.get("variant")).and_then(|v| v.as_str()).unwrap_or(""),
        r["request_bytes"], r["response_bytes"],
        c["p50_ms"].as_f64().unwrap(), c["p95_ms"].as_f64().unwrap(),
        d["p50_ms"].as_f64().unwrap(), d["p95_ms"].as_f64().unwrap(),
        w["p50_ms"].as_f64().unwrap(), w["p95_ms"].as_f64().unwrap(),
    );
}

/// Full measurement matrix. `#[ignore]`: run explicitly in release (see module docs).
#[test]
#[ignore = "performance measurement; run with --release --ignored --nocapture"]
fn measure_rust_sot_matrix() {
    let host = HostState::new().unwrap();
    let mut rows = Vec::new();
    for n in sizes() {
        let runs = runs_for(n);
        for shape in [Shape::Chain, Shape::FanIn, Shape::FanInSynced] {
            if !matches!(shape, Shape::FanInSynced) {
                for full in [false, true] {
                    rows.push(measure_graph(&host, shape, n, full, runs));
                    print_row(rows.last().unwrap());
                }
            }
            for r in measure_edit(&host, shape, n, runs) {
                print_row(&r);
                rows.push(r);
            }
        }
    }
    if let Ok(path) = std::env::var("DWH_PERF_OUT") {
        std::fs::write(path, serde_json::to_string_pretty(&json!({ "rows": rows })).unwrap()).unwrap();
    }
}

/// Cheap always-on smoke so the harness itself cannot rot (100 queries, 3 runs, no timing asserts).
#[test]
fn perf_harness_smoke_100() {
    let host = HostState::new().unwrap();
    for shape in [Shape::Chain, Shape::FanIn] {
        let g = measure_graph(&host, shape, 100, true, 3);
        assert!(g["response_bytes"].as_u64().unwrap() > 0);
        for r in measure_edit(&host, shape, 100, 3) {
            assert!(r["response_bytes"].as_u64().unwrap() > 0);
        }
    }
}
