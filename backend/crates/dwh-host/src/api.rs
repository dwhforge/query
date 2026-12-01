//! Command dispatch — Electron IPC → JSON-RPC (camelCase args).

use crate::secrets_io;
use crate::settings_io;
use dwh_engine::{
    clear_join_prepare as run_clear_join_prepare, set_extensions_dir, DbSession, JoinKeySide,
    JoinPrepareProgress, QueryCancelHandle, PREVIEW_SAMPLE_LIMIT,
};
use dwh_pipeline::{
    resolve_operation, ConnectionBinding, ConnectionDef, ExecutionEngine, LoweredOperation,
    ObjectTarget, ProjectReference, QueryDef, ResolveInput, ResolveKind, SourceDef, TransformationStep,
    WarehouseDialect, Workspace,
};
use crate::wire_dto::PreviewArgs;
use crate::error::{HostError, RpcError};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use crate::command_catalog;
use crate::heavy_scheduler::HeavyBackend;

static FIXTURES_DIR: OnceLock<PathBuf> = OnceLock::new();

/// Durable review data lives beside the saved project, never in a renderer
/// cache. Transfer the project file plus sibling `.matching` directory for
/// another operator. Neither the slot nor the project UID may escape the root.
pub(crate) fn matching_progress_root(project_file: &str, project_uid: &str) -> Result<PathBuf, String> {
    if project_uid.is_empty() || project_uid.len() > 128 ||
        !project_uid.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-') {
        return Err("Invalid project UID for Matching progress".into());
    }
    let path = fs::canonicalize(project_file).map_err(|_| "Save the project file to disk before saving Matching progress".to_string())?;
    if !path.is_file() { return Err("Matching progress requires a saved project file".into()); }
    let filename = path.file_name().and_then(|x| x.to_str()).ok_or("Invalid project file name")?;
    Ok(path.with_file_name(format!("{filename}.matching")).join(project_uid))
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AppSession {
    #[serde(default)]
    pub(crate) last_project_path: Option<String>,
}

pub(crate) fn session_file() -> Result<PathBuf, String> {
    Ok(secrets_io::dwh_home_dir()?.join("session.json"))
}

pub(crate) fn remember_project_path(path: &str) -> Result<(), String> {
    let file = session_file()?;
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let session = AppSession {
        last_project_path: Some(path.to_string()),
    };
    let json = serde_json::to_string_pretty(&session).map_err(|e| e.to_string())?;
    fs::write(file, json).map_err(|e| e.to_string())
}

fn fixtures_dir_complete(dir: &Path) -> bool {
    dir.join("sample.csv").is_file()
        && dir.join("dim_region.csv").is_file()
        && dir.join("sales_eu.csv").is_file()
        && dir.join("sales_us.csv").is_file()
        && dir.join("sparse_sales.csv").is_file()
        && dir.join("dim_channel.csv").is_file()
}

fn set_fixtures_dir(dir: PathBuf) {
    let _ = FIXTURES_DIR.set(dir);
}

/// Resolve extensions + fixtures from env / beside binary / repo.
pub fn configure_paths() {
    if let Ok(ext) = std::env::var("DWH_EXTENSIONS_DIR") {
        let p = PathBuf::from(ext);
        if p.is_dir() {
            eprintln!("[dwh-host] extensions (env): {}", p.display());
            set_extensions_dir(p);
        }
    } else if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            for cand in [
                parent.join("extensions"),
                parent.join("resources").join("extensions"),
            ] {
                if cand.is_dir() {
                    eprintln!("[dwh-host] extensions: {}", cand.display());
                    set_extensions_dir(cand);
                    break;
                }
            }
        }
    }
    if FIXTURES_DIR.get().is_none() {
        // fall through — find later
    }

    if let Ok(fx) = std::env::var("DWH_FIXTURES_DIR") {
        let p = PathBuf::from(fx);
        if fixtures_dir_complete(&p) {
            eprintln!("[dwh-host] fixtures (env): {}", p.display());
            set_fixtures_dir(p);
            return;
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            for cand in [
                parent.join("fixtures"),
                parent.join("resources").join("fixtures"),
            ] {
                if fixtures_dir_complete(&cand) {
                    eprintln!("[dwh-host] fixtures: {}", cand.display());
                    set_fixtures_dir(cand);
                    return;
                }
            }
        }
    }
    let dev = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures");
    if fixtures_dir_complete(&dev) {
        eprintln!("[dwh-host] fixtures (dev): {}", dev.display());
        set_fixtures_dir(dev);
    }
    let dev_ext = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../extensions");
    if std::env::var_os("DWH_EXTENSIONS_DIR").is_none() && dev_ext.is_dir() {
        set_extensions_dir(dev_ext);
    }
}

pub(crate) fn find_fixtures_dir() -> Result<PathBuf, String> {
    if let Some(dir) = FIXTURES_DIR.get() {
        if fixtures_dir_complete(dir) {
            return Ok(dir.clone());
        }
    }
    configure_paths();
    FIXTURES_DIR
        .get()
        .cloned()
        .filter(|d| fixtures_dir_complete(d))
        .ok_or_else(|| {
            "Could not find fixtures/ (sample, dim_region, sales_eu, sales_us)".into()
        })
}

pub(crate) fn dbt_bin_candidates() -> Vec<PathBuf> {
    let mut extra = Vec::new();
    // ADR-0021: custom venv from Options first when set.
    if let Ok(settings) = settings_io::load_settings() {
        let venv = settings.dbt_venv_path.trim();
        if !venv.is_empty() {
            extra.push(settings_io::dbt_bin_in_venv(Path::new(venv)));
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            extra.push(parent.join("dbt-venv/bin/dbt"));
            extra.push(parent.join("resources").join("dbt-venv/bin/dbt"));
        }
    }
    if let Ok(home) = secrets_io::dwh_home_dir() {
        extra.push(home.join("dbt-venv/bin/dbt"));
    }
    extra.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../dbt-venv/bin/dbt"));
    extra
}

fn fixture_csv(fixtures: &Path, name: &str) -> Result<String, String> {
    fixtures
        .join(name)
        .canonicalize()
        .map_err(|e| format!("fixture {name}: {e}"))
        .map(|p| p.to_string_lossy().into_owned())
}

fn demo_sales(fixtures: &Path) -> Result<Workspace, String> {
    let fact = fixture_csv(fixtures, "sample.csv")?;
    let dim = fixture_csv(fixtures, "dim_region.csv")?;
    Ok(Workspace {
        queries: vec![
            QueryDef {
                id: "dim_region".into(),
                name: "dim_region".into(),
                steps: vec![TransformationStep::LoadCsv { path: dim, path_kind: Default::default() }],
                execution: Default::default(),
            },
            QueryDef {
                id: "sales".into(),
                name: "sales".into(),
                steps: vec![TransformationStep::LoadCsv { path: fact, path_kind: Default::default() }],
                execution: Default::default(),
            },
            QueryDef {
                id: "sales_clean".into(),
                name: "sales_clean".into(),
                steps: vec![
                    TransformationStep::FromQuery {
                        query_id: "sales".into(),
                    },
                    TransformationStep::RenameColumn {
                        from: "amount".into(),
                        to: "revenue".into(),
                    },
                    TransformationStep::SelectColumns {
                        columns: vec![
                            "date".into(),
                            "region".into(),
                            "revenue".into(),
                            "qty".into(),
                        ],
                    },
                    TransformationStep::DeriveColumn {
                        name: "amount_per_unit".into(),
                        expression: "revenue / nullif(qty, 0)".into(),
                        mode: Default::default(),
                        op: None,
                        sql_dialect: None,
                    },
                ],
                execution: Default::default(),
            },
            QueryDef {
                id: "fact_sales".into(),
                name: "fact_sales".into(),
                steps: vec![
                    TransformationStep::FromQuery {
                        query_id: "sales".into(),
                    },
                    TransformationStep::Join {
                        right_query_id: "dim_region".into(),
                        join_type: dwh_pipeline::JoinType::Inner,
                        left_on: vec!["region".into()],
                        right_on: vec!["region".into()],
                    },
                    // Mart projection — Join Lens still shows full left/right parents
                    // (e.g. date on left) even when dropped from the result.
                    TransformationStep::SelectColumns {
                        columns: vec![
                            "region".into(),
                            "amount".into(),
                            "qty".into(),
                            "region_name".into(),
                        ],
                    },
                    TransformationStep::Filter {
                        condition: "amount > 1000".into(),
                    },
                ],
                execution: Default::default(),
            },
            QueryDef {
                id: "top_sales".into(),
                name: "top_sales".into(),
                steps: vec![
                    TransformationStep::FromQuery {
                        query_id: "sales".into(),
                    },
                    TransformationStep::SortBy {
                        column: "qty".into(),
                        descending: true,
                    },
                    TransformationStep::Limit { n: 10 },
                ],
                execution: Default::default(),
            },
            QueryDef {
                id: "top_by_region".into(),
                name: "top_by_region".into(),
                steps: vec![
                    TransformationStep::FromQuery {
                        query_id: "fact_sales".into(),
                    },
                    TransformationStep::GroupBy {
                        dimensions: vec!["region".into()],
                        aggregates: vec![
                            "sum(qty) as qty".into(),
                            "sum(amount) as amount".into(),
                            "count(*) as n_rows".into(),
                        ],
                    },
                    TransformationStep::SortBy {
                        column: "qty".into(),
                        descending: true,
                    },
                    TransformationStep::Limit { n: 10 },
                ],
                execution: Default::default(),
            },
        ],
        focus_query_id: "top_by_region".into(),
        key_maps: vec![],
    })
}

fn demo_union(fixtures: &Path) -> Result<Workspace, String> {
    let eu = fixture_csv(fixtures, "sales_eu.csv")?;
    let us = fixture_csv(fixtures, "sales_us.csv")?;
    Ok(Workspace {
        queries: vec![
            QueryDef {
                id: "sales_eu".into(),
                name: "sales_eu".into(),
                steps: vec![TransformationStep::LoadCsv { path: eu, path_kind: Default::default() }],
                execution: Default::default(),
            },
            QueryDef {
                id: "sales_us".into(),
                name: "sales_us".into(),
                steps: vec![TransformationStep::LoadCsv { path: us, path_kind: Default::default() }],
                execution: Default::default(),
            },
            QueryDef {
                id: "sales_all".into(),
                name: "sales_all".into(),
                steps: vec![
                    TransformationStep::FromQuery {
                        query_id: "sales_eu".into(),
                    },
                    TransformationStep::Append {
                        other_query_ids: vec!["sales_us".into()],
                    },
                ],
                execution: Default::default(),
            },
            QueryDef {
                id: "by_region".into(),
                name: "by_region".into(),
                steps: vec![
                    TransformationStep::FromQuery {
                        query_id: "sales_all".into(),
                    },
                    TransformationStep::GroupBy {
                        dimensions: vec!["region".into()],
                        aggregates: vec![
                            "sum(qty) as qty".into(),
                            "sum(amount) as amount".into(),
                            "count(*) as n_rows".into(),
                        ],
                    },
                    TransformationStep::SortBy {
                        column: "amount".into(),
                        descending: true,
                    },
                ],
                execution: Default::default(),
            },
        ],
        focus_query_id: "by_region".into(),
        key_maps: vec![],
    })
}

fn demo_sql(fixtures: &Path) -> Result<Workspace, String> {
    let fact = fixture_csv(fixtures, "sample.csv")?;
    Ok(Workspace {
        queries: vec![
            QueryDef {
                id: "calendar".into(),
                name: "calendar".into(),
                steps: vec![TransformationStep::SqlModel {
                    raw_sql: "select * from (values \
                        (date '2024-01-01', 'EU'), \
                        (date '2024-01-02', 'US'), \
                        (date '2024-01-03', 'EU'), \
                        (date '2024-01-04', 'APAC'), \
                        (date '2024-01-05', 'EU'), \
                        (date '2024-01-06', 'US'), \
                        (date '2024-01-07', 'EU'), \
                        (date '2024-01-08', 'APAC'), \
                        (date '2024-01-09', 'EU'), \
                        (date '2024-01-10', 'US')\
                    ) as t(day, region)"
                        .into(),
                }],
                execution: Default::default(),
            },
            QueryDef {
                id: "sales".into(),
                name: "sales".into(),
                steps: vec![TransformationStep::LoadCsv { path: fact, path_kind: Default::default() }],
                execution: Default::default(),
            },
            QueryDef {
                id: "sales_enriched".into(),
                name: "sales_enriched".into(),
                steps: vec![
                    TransformationStep::FromQuery {
                        query_id: "sales".into(),
                    },
                    TransformationStep::CustomSql {
                        raw_sql: "select *, row_number() over (\
                            partition by region order by amount desc\
                        ) as region_rank from {{prev_step}}"
                            .into(),
                    },
                ],
                execution: Default::default(),
            },
            QueryDef {
                id: "sales_top3".into(),
                name: "sales_top3".into(),
                steps: vec![
                    TransformationStep::FromQuery {
                        query_id: "sales_enriched".into(),
                    },
                    TransformationStep::Filter {
                        condition: "region_rank <= 3".into(),
                    },
                ],
                execution: Default::default(),
            },
        ],
        focus_query_id: "sales_enriched".into(),
        key_maps: vec![],
    })
}

/// Two sequential RIGHT OUTER joins — dims keep rows missing from sparse fact.
/// Select each Join step for Join Lens; second RIGHT can drop unmatched lefts
/// from the first join (RIGHT privileges the new right side).
fn demo_right_joins(fixtures: &Path) -> Result<Workspace, String> {
    let sparse = fixture_csv(fixtures, "sparse_sales.csv")?;
    let dim_r = fixture_csv(fixtures, "dim_region.csv")?;
    let dim_c = fixture_csv(fixtures, "dim_channel.csv")?;
    Ok(Workspace {
        queries: vec![
            QueryDef {
                id: "dim_region".into(),
                name: "dim_region".into(),
                steps: vec![TransformationStep::LoadCsv { path: dim_r, path_kind: Default::default() }],
                execution: Default::default(),
            },
            QueryDef {
                id: "dim_channel".into(),
                name: "dim_channel".into(),
                steps: vec![TransformationStep::LoadCsv { path: dim_c, path_kind: Default::default() }],
                execution: Default::default(),
            },
            QueryDef {
                id: "sparse_sales".into(),
                name: "sparse_sales".into(),
                steps: vec![TransformationStep::LoadCsv { path: sparse, path_kind: Default::default() }],
                execution: Default::default(),
            },
            QueryDef {
                id: "coverage".into(),
                name: "coverage".into(),
                steps: vec![
                    TransformationStep::FromQuery {
                        query_id: "sparse_sales".into(),
                    },
                    TransformationStep::Join {
                        right_query_id: "dim_region".into(),
                        join_type: dwh_pipeline::JoinType::Right,
                        left_on: vec!["region".into()],
                        right_on: vec!["region".into()],
                    },
                    TransformationStep::Join {
                        right_query_id: "dim_channel".into(),
                        join_type: dwh_pipeline::JoinType::Right,
                        left_on: vec!["channel".into()],
                        right_on: vec!["channel".into()],
                    },
                ],
                execution: Default::default(),
            },
        ],
        focus_query_id: "coverage".into(),
        key_maps: vec![],
    })
}

/// F&B company-name mapping lab (ADR-0020).
/// 15 brands × 60 days: `sales_daily` vs `res_consumption` spell names differently;
/// `dim_company` is canonical; KeyMap aliases → company_id; daily PnL → monthly.
/// Non-lexical sales leftovers (Auto / LLM): `DEO`→UBL (NYSE), SAB→ABEV (old name).
fn demo_keymap(fixtures: &Path) -> Result<Workspace, String> {
    use dwh_pipeline::{KeyMapDef, KeyMapEntry};
    let sales = fixture_csv(fixtures, "sales_daily.csv")?;
    let spend = fixture_csv(fixtures, "res_consumption.csv")?;
    let dim = fixture_csv(fixtures, "dim_company.csv")?;

    let mut company_map = KeyMapDef::new("map_company_alias", "F&B company aliases");
    // sales_daily `company` + res_consumption `org_name` → dim_company.company_id
    //
    // Intentionally LEFT UNMAPPED for Join Lens Auto / LLM (not fuzzy-resolvable):
    //   DEO                         → UBL   (NYSE ticker for Diageo; dim id is UBL)
    //   The South African Breweries → ABEV  (historical predecessor of AB InBev)
    // Near-lexical leftovers (Probe / fuzzy / Add to map…):
    //   SBUX, McDonalds, Costa, RedBull GmbH
    company_map.entries = vec![
        KeyMapEntry::pair("STARBUCKS CORP", "STBUX"),
        KeyMapEntry::pair("Nestle SA", "NESTLE"),
        KeyMapEntry::pair("NESTLÉ INTERNATIONAL", "NESTLE"),
        KeyMapEntry::pair("Coca Cola Co", "KO"),
        KeyMapEntry::pair("THE COCA-COLA COMPANY", "KO"),
        KeyMapEntry::pair("Pepsi Co", "PEP"),
        KeyMapEntry::pair("PEPSICO INC", "PEP"),
        KeyMapEntry::pair("Danone Group", "DANO"),
        KeyMapEntry::pair("DANONE SA", "DANO"),
        // spend-side legal name only — sales uses ticker DEO (unmapped, LLM lab)
        KeyMapEntry::pair("DIAGEO PLC", "UBL"),
        KeyMapEntry::pair("Heineken NV", "HEIN"),
        KeyMapEntry::pair("HEINEKEN N.V.", "HEIN"),
        // spend-side only — sales uses old name "The South African Breweries" (unmapped)
        KeyMapEntry::pair("AB INBEV", "ABEV"),
        KeyMapEntry::pair("Yum Brands", "YUM"),
        KeyMapEntry::pair("YUM! BRANDS INC", "YUM"),
        KeyMapEntry::pair("Mondelez Int", "MOND"),
        KeyMapEntry::pair("MONDELEZ INTERNATIONAL", "MOND"),
        KeyMapEntry::pair("Unilever PLC", "UNIL"),
        KeyMapEntry::pair("UNILEVER N.V.", "UNIL"),
        KeyMapEntry::pair("Keurig DrPepper", "KDP"),
        KeyMapEntry::pair("KEURIG DR PEPPER", "KDP"),
    ];

    Ok(Workspace {
        queries: vec![
            QueryDef {
                id: "dim_company".into(),
                name: "dim_company".into(),
                steps: vec![TransformationStep::LoadCsv { path: dim, path_kind: Default::default() }],
                execution: Default::default(),
            },
            QueryDef {
                id: "sales_daily".into(),
                name: "sales_daily".into(),
                steps: vec![TransformationStep::LoadCsv { path: sales, path_kind: Default::default() }],
                execution: Default::default(),
            },
            QueryDef {
                id: "res_consumption".into(),
                name: "res_consumption".into(),
                steps: vec![TransformationStep::LoadCsv { path: spend, path_kind: Default::default() }],
                execution: Default::default(),
            },
            // Case A — no map: sales names ≠ company_id → Join Lens Probe / Add to map…
            QueryDef {
                id: "dirty_join".into(),
                name: "dirty_join".into(),
                steps: vec![
                    TransformationStep::FromQuery {
                        query_id: "sales_daily".into(),
                    },
                    TransformationStep::Join {
                        right_query_id: "dim_company".into(),
                        join_type: dwh_pipeline::JoinType::Left,
                        left_on: vec!["company".into()],
                        right_on: vec!["company_id".into()],
                    },
                ],
                execution: Default::default(),
            },
            // Case B — continue sales_daily → map spellings → company_id + dim
            QueryDef {
                id: "sales_canon".into(),
                name: "sales_canon".into(),
                steps: vec![
                    TransformationStep::FromQuery {
                        query_id: "sales_daily".into(),
                    },
                    TransformationStep::ApplyKeyMap {                         columns: vec!["company".into()],
                        output_bindings: vec![],
                        as_of_column: None,
                        map_id: company_map.id.clone().into(),
                        entries: company_map.entries.clone(),
                    },
                    TransformationStep::RenameColumn {
                        from: "company".into(),
                        to: "company_id".into(),
                    },
                    TransformationStep::Join {
                        right_query_id: "dim_company".into(),
                        join_type: dwh_pipeline::JoinType::Left,
                        left_on: vec!["company_id".into()],
                        right_on: vec!["company_id".into()],
                    },
                ],
                execution: Default::default(),
            },
            // Case B' — continue res_consumption → same map on org_name
            QueryDef {
                id: "spend_canon".into(),
                name: "spend_canon".into(),
                steps: vec![
                    TransformationStep::FromQuery {
                        query_id: "res_consumption".into(),
                    },
                    TransformationStep::ApplyKeyMap {                         columns: vec!["org_name".into()],
                        output_bindings: vec![],
                        as_of_column: None,
                        map_id: company_map.id.clone().into(),
                        entries: company_map.entries.clone(),
                    },
                    TransformationStep::RenameColumn {
                        from: "org_name".into(),
                        to: "company_id".into(),
                    },
                ],
                execution: Default::default(),
            },
            // Case C — one row per company×day: units, revenue, spend, cleaned net
            QueryDef {
                id: "daily_pnl".into(),
                name: "daily_pnl".into(),
                steps: vec![
                    TransformationStep::FromQuery {
                        query_id: "sales_canon".into(),
                    },
                    TransformationStep::Join {
                        right_query_id: "spend_canon".into(),
                        join_type: dwh_pipeline::JoinType::Left,
                        left_on: vec!["company_id".into(), "day".into()],
                        right_on: vec!["company_id".into(), "day".into()],
                    },
                    TransformationStep::SelectColumns {
                        columns: vec![
                            "company_name".into(),
                            "company_id".into(),
                            "category".into(),
                            "day".into(),
                            "units".into(),
                            "revenue".into(),
                            "spend".into(),
                        ],
                    },
                    TransformationStep::DeriveColumn {
                        name: "net_revenue".into(),
                        expression: "revenue - coalesce(spend, 0)".into(),
                        mode: Default::default(),
                        op: None,
                        sql_dialect: None,
                    },
                    TransformationStep::SortBy {
                        column: "day".into(),
                        descending: false,
                    },
                ],
                execution: Default::default(),
            },
            // Case D — monthly rollup of cleaned net
            QueryDef {
                id: "monthly_pnl".into(),
                name: "monthly_pnl".into(),
                steps: vec![
                    TransformationStep::FromQuery {
                        query_id: "daily_pnl".into(),
                    },
                    TransformationStep::DeriveColumn {
                        name: "month".into(),
                        expression: "strftime(day::DATE, '%Y-%m')".into(),
                        mode: Default::default(),
                        op: None,
                        sql_dialect: None,
                    },
                    TransformationStep::GroupBy {
                        dimensions: vec![
                            "company_name".into(),
                            "category".into(),
                            "month".into(),
                        ],
                        aggregates: vec![
                            "sum(units) as units".into(),
                            "sum(revenue) as revenue".into(),
                            "sum(spend) as spend".into(),
                            "sum(net_revenue) as net_revenue".into(),
                            "count(*) as n_days".into(),
                        ],
                    },
                    TransformationStep::SortBy {
                        column: "month".into(),
                        descending: false,
                    },
                ],
                execution: Default::default(),
            },
        ],
        // Land on dirty join so Probe shows unmatched names → Add to map…
        focus_query_id: "dirty_join".into(),
        key_maps: vec![company_map],
    })
}

pub(crate) fn load_demo_workspace(name: &str) -> Result<Workspace, String> {
    if name.trim().eq_ignore_ascii_case("mapping_quality") {
        let cache = crate::secrets_io::dwh_home_dir()?.join("demos");
        return crate::demo_mapping_quality::load(&cache);
    }
    let fixtures = find_fixtures_dir()?;
    use crate::demo_help_labs as help_labs;
    use crate::demo_keymap_labs as labs;
    match name.trim().to_ascii_lowercase().as_str() {
        "sales" | "sample" | "" => demo_sales(&fixtures),
        "union" => demo_union(&fixtures),
        "sql" | "sql_hybrid" | "hybrid" => demo_sql(&fixtures),
        "right" | "right_joins" | "coverage" => demo_right_joins(&fixtures),
        "keymap" | "key_map" | "mapping" | "aliases" => demo_keymap(&fixtures),
        "recon_ship_sales" | "recon" | "ship_sales" => {
            help_labs::demo_recon_ship_sales(&fixtures)
        }
        "name_id_match" | "name_id" | "crm_erp_names" => {
            help_labs::demo_name_id_match(&fixtures)
        }
        "name_region_match" | "name_region" | "pos_vendor_region" | "matching_region" => {
            help_labs::demo_name_region_match(&fixtures)
        }
        "keymap_crosswalk" | "crosswalk" => labs::demo_keymap_crosswalk(&fixtures),
        "keymap_dual" | "dual" => labs::demo_keymap_dual(&fixtures),
        "keymap_codes" | "codes" => labs::demo_keymap_codes(&fixtures),
        "keymap_hop" | "hop" => labs::demo_keymap_hop(&fixtures),
        "keymap_offer" | "offer" | "composite" => labs::demo_keymap_offer(&fixtures),
        "keymap_pg" | "keymap_pg_crosswalk" | "pg_crosswalk" => {
            labs::demo_keymap_pg_crosswalk(&fixtures)
        }
        "keymap_pg_dual" | "pg_dual" => labs::demo_keymap_pg_dual(&fixtures),
        "keymap_pg_seed" | "pg_seed" => labs::demo_keymap_pg_seed(&fixtures),
        "keymap_ref" | "ref" => labs::demo_keymap_ref(&fixtures),
        "keymap_mixed" | "mixed" => labs::demo_keymap_mixed(&fixtures),
        "keymap_parquet" | "parquet" => labs::demo_keymap_parquet(&fixtures),
        other => Err(format!(
            "Unknown demo '{other}'. Open Help Lab for the catalog, or use: sales | union | sql | \
             right | keymap | recon_ship_sales | name_id_match | name_region_match | keymap_crosswalk | …"
        )),
    }
}

fn cites_external(ws: &Workspace) -> bool {
    ws.queries.iter().any(|q| {
        q.steps.iter().any(|step| match step {
            TransformationStep::FromQuery { query_id }
            | TransformationStep::Join {
                right_query_id: query_id,
                ..
            }
            | TransformationStep::ApplyKeyMap {
                map_id: query_id, ..
            } => matches!(query_id, ObjectTarget::External { .. }),
            TransformationStep::Append { other_query_ids } => other_query_ids
                .iter()
                .any(|id| matches!(id, ObjectTarget::External { .. })),
            TransformationStep::SqlModel { raw_sql }
            | TransformationStep::CustomSql { raw_sql }
            | TransformationStep::DeriveColumn {
                expression: raw_sql,
                ..
            } => raw_sql.contains("{{xref:"),
            _ => false,
        })
    })
}

/// Lower a reference closure once (ADR-0025). Local operations stay on the
/// workspace the caller sent.
pub(crate) fn lower_for_operation(
    workspace: &Workspace,
    sources: &[SourceDef],
    connections: &[ConnectionDef],
    project_file: Option<&str>,
    project_uid: Option<&str>,
    references: &[ProjectReference],
    connection_bindings: &[ConnectionBinding],
    execution_engine: Option<WarehouseDialect>,
    kind: ResolveKind,
    published_fallback: Vec<String>,
) -> Result<LoweredOperation, String> {
    // ADR-0043: resolve relative Load/Source paths against the project file (local too).
    let pf = project_file.filter(|s| !s.is_empty()).map(Path::new);
    let mut local_ws = workspace.clone();
    let mut local_sources = sources.to_vec();
    dwh_pipeline::resolve_workspace_file_paths(pf, &mut local_ws, &mut local_sources)?;

    if !cites_external(&local_ws) {
        return Ok(LoweredOperation {
            workspace: local_ws,
            sources: local_sources,
            published_query_ids: published_fallback,
            provenance_json: None,
        });
    }
    let available: Vec<String> = connections.iter().map(|c| c.id.clone()).collect();
    resolve_operation(&ResolveInput {
        root_file: Path::new(project_file.unwrap_or("")),
        project_uid: project_uid.unwrap_or(""),
        execution_engine: ExecutionEngine::from_dialect(
            execution_engine.unwrap_or(WarehouseDialect::Duckdb),
        ),
        references,
        connection_bindings,
        workspace: &local_ws,
        sources: &local_sources,
        available_connections: &available,
        kind,
    })
}

/// Join / model RPCs pin focus to the host (or model) query before lowering.
pub(crate) fn lower_focused(
    workspace: &Workspace,
    focus_query_id: &str,
    sources: &[SourceDef],
    connections: &[ConnectionDef],
    project_file: Option<&str>,
    project_uid: Option<&str>,
    references: &[ProjectReference],
    connection_bindings: &[ConnectionBinding],
    execution_engine: Option<WarehouseDialect>,
) -> Result<(Workspace, Vec<SourceDef>), String> {
    let mut ws = workspace.clone();
    ws.focus_query_id = focus_query_id.to_string();
    let lowered = lower_for_operation(
        &ws,
        sources,
        connections,
        project_file,
        project_uid,
        references,
        connection_bindings,
        execution_engine,
        ResolveKind::Preview,
        Vec::new(),
    )?;
    Ok((lowered.workspace, lowered.sources))
}

pub(crate) fn parse_join_side(side: &str) -> Result<JoinKeySide, String> {
    match side.trim().to_ascii_lowercase().as_str() {
        "left" => Ok(JoinKeySide::Left),
        "right" => Ok(JoinKeySide::Right),
        other => Err(format!("side must be 'left' or 'right' (got '{other}')").into()),
    }
}

/// Small LRU for structural DuckDB previews (LIMIT 50). Avoids recompile+rerun
/// when the UI re-requests the same workspace (step select, tab switch, Lens).
pub(crate) struct PreviewCache {
    map: HashMap<u64, Value>,
    order: Vec<u64>,
    capacity: usize,
}

impl PreviewCache {
    fn new(capacity: usize) -> Self {
        Self {
            map: HashMap::new(),
            order: Vec::new(),
            capacity,
        }
    }

    fn get(&mut self, key: u64) -> Option<Value> {
        if !self.map.contains_key(&key) {
            return None;
        }
        self.order.retain(|k| *k != key);
        self.order.push(key);
        self.map.get(&key).cloned()
    }

    fn insert(&mut self, key: u64, value: Value) {
        if self.map.insert(key, value).is_none() {
            self.order.push(key);
        } else {
            self.order.retain(|k| *k != key);
            self.order.push(key);
        }
        while self.order.len() > self.capacity {
            if let Some(old) = self.order.first().copied() {
                self.order.remove(0);
                self.map.remove(&old);
            } else {
                break;
            }
        }
    }

    fn clear(&mut self) {
        self.map.clear();
        self.order.clear();
    }
}

pub(crate) fn fingerprint_json(parts: &[&Value]) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for p in parts {
        if let Ok(bytes) = serde_json::to_vec(p) {
            bytes.hash(&mut h);
        }
    }
    h.finish()
}

pub struct HostState {
    pub db: Mutex<DbSession>,
    /// Outside `db` so a new preview can cancel without waiting on the conn lock.
    preview_cancel: QueryCancelHandle,
    pub(crate) preview_cache: Mutex<PreviewCache>,
    /// Process-local Matching acquire/retrieve evidence (Phase 1b). Not an editor session.
    pub(crate) matching_run_cache: Mutex<crate::matching_run_cache::MatchingRunCache>,
    /// Prepare progress — readable without taking `db` (poll while TEMP builds).
    pub(crate) join_prep_progress: Mutex<JoinPrepareProgress>,
    /// Cross-connection filesystem mutation gate (export dirs, projects, settings, …).
    pub(crate) resources: crate::resource_gate::ResourceGate,
}

impl HostState {
    pub fn new() -> Result<Arc<Self>, String> {
        configure_paths();
        let db = DbSession::new()?;
        let preview_cancel = db.cancel_handle();
        Ok(Arc::new(Self {
            db: Mutex::new(db),
            preview_cancel,
            preview_cache: Mutex::new(PreviewCache::new(8)),
            matching_run_cache: Mutex::new(crate::matching_run_cache::MatchingRunCache::default()),
            join_prep_progress: Mutex::new(JoinPrepareProgress::default()),
            resources: crate::resource_gate::ResourceGate::new(),
        }))
    }

    /// Cancel the DuckDB query currently running (preview / diagnostics).
    pub fn interrupt_running_query(&self) {
        self.preview_cancel.interrupt();
        // Drop prepare/diagnostics progress so UI polling does not keep "active"
        // after Cancel while the heavy worker unwinds the interrupted query.
        if let Ok(mut g) = self.join_prep_progress.lock() {
            *g = JoinPrepareProgress::default();
        }
    }

    /// Snapshot of join-prepare progress (readable without taking `db`).
    pub fn join_prep_progress_snapshot(&self) -> JoinPrepareProgress {
        self.join_prep_progress
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    /// After KeyMap/warehouse writes: drop stale preview + join-prepare caches.
    fn invalidate_caches_after_mutation(&self, cmd: &str) {
        if cmd != "write_key_map" && cmd != "matching_dataset_publish_source" {
            return;
        }
        if let Ok(mut cache) = self.preview_cache.lock() {
            cache.clear();
        }
        if let Ok(db) = self.db.lock() {
            let _ = run_clear_join_prepare(&db);
        }
        if let Ok(mut g) = self.join_prep_progress.lock() {
            *g = JoinPrepareProgress::default();
        }
    }

    /// Execute one heavy command to completion on the calling thread (blocking).
    ///
    /// No scheduling happens here: lane supersession / FIFO / one-at-a-time live in
    /// [`crate::heavy_scheduler::HeavyScheduler`] (transport). Direct callers (tests,
    /// in-process use) get plain synchronous execution; the `db` mutex still serializes.
    pub fn execute_heavy(&self, cmd: &str, args: Value) -> Result<Value, RpcError> {
        let result = self.dispatch_heavy_job(cmd, args);
        if result.is_ok() {
            self.invalidate_caches_after_mutation(cmd);
        }
        result
    }

}

/// The heavy scheduler's view of `HostState` (queueing lives in `heavy_scheduler`).
impl HeavyBackend for HostState {
    fn cache_hit(&self, cmd: &str, args: &Value) -> Option<Value> {
        self.preview_cache_lookup(cmd, args)
    }

    fn on_enqueue(&self, cmd: &str) {
        // Prepare: surface "queued" immediately so UI is not stuck on client "Starting…".
        if cmd == "prepare_join_inputs" {
            if let Ok(mut g) = self.join_prep_progress.lock() {
                *g = JoinPrepareProgress {
                    active: true,
                    fraction: 0.01,
                    stage: "queued".into(),
                    message: "Queued — waiting for engine…".into(),
                    left_expensive: None,
                    right_expensive: None,
                };
            }
            // Drop a running preview so prepare can take the conn sooner.
            self.interrupt_running_query();
        }
    }

    fn execute(&self, cmd: &str, args: Value) -> Result<Value, RpcError> {
        self.execute_heavy(cmd, args)
    }

    fn on_panic(&self, _cmd: &str) {
        // A panic while holding `db` poisons it; keep serving the next job.
        self.db.clear_poison();
        if let Ok(mut g) = self.join_prep_progress.lock() {
            *g = JoinPrepareProgress::default();
        }
    }
}

impl HostState {
    pub(crate) fn preview_cache_lookup(&self, cmd: &str, args: &Value) -> Option<Value> {
        let a: PreviewArgs = serde_json::from_value(args.clone()).ok()?;
        let key = match cmd {
            "preview_pipeline" => {
                let steps = a.steps.as_ref()?;
                let conns = a.connections.clone().unwrap_or_default();
                let steps_v = serde_json::to_value(steps).ok()?;
                let conns_v = serde_json::to_value(&conns).ok()?;
                fingerprint_json(&[
                    &Value::String("pipeline".into()),
                    &steps_v,
                    &conns_v,
                ])
            }
            "preview_workspace" | "describe_workspace" => {
                let ws = a.workspace.as_ref()?;
                let conns = a.connections.clone().unwrap_or_default();
                let sources = a.sources.clone().unwrap_or_default();
                let ws_v = serde_json::to_value(ws).ok()?;
                let conns_v = serde_json::to_value(&conns).ok()?;
                let sources_v = serde_json::to_value(&sources).ok()?;
                let kind = if cmd == "describe_workspace" {
                    "describe"
                } else {
                    "workspace"
                };
                if cmd == "preview_workspace" {
                    // ADR-0041: sample vs full must not share a cache entry.
                    let limit_v = if a.full_preview {
                        Value::String("full".into())
                    } else {
                        Value::Number(a.row_limit.unwrap_or(PREVIEW_SAMPLE_LIMIT).into())
                    };
                    fingerprint_json(&[
                        &Value::String(kind.into()),
                        &ws_v,
                        &conns_v,
                        &sources_v,
                        &limit_v,
                    ])
                } else {
                    fingerprint_json(&[
                        &Value::String(kind.into()),
                        &ws_v,
                        &conns_v,
                        &sources_v,
                    ])
                }
            }
            _ => return None,
        };
        self.preview_cache.lock().ok()?.get(key)
    }

    /// Heavy commands run through the typed registry (ADR-0056); handlers take `db` themselves.
    fn dispatch_heavy_job(&self, cmd: &str, args: Value) -> Result<Value, RpcError> {
        crate::command_registry::dispatch(self, cmd, args)
    }

    /// Typed registry dispatch (ADR-0029 / ADR-0056): every public command is registered in
    /// [`crate::command_registry::REGISTRY`]; unregistered names are `unknown command '…'`.
    pub fn dispatch(&self, cmd: &str, args: Value) -> Result<Value, RpcError> {
        let Some(reg) = crate::command_registry::lookup(cmd) else {
            return Err(crate::command_registry::unknown_command(cmd));
        };
        if reg.meta.is_heavy() {
            return self.execute_heavy(cmd, args);
        }
        // Ordered-lane commands that are not db-free queue behind DuckDB users: take and
        // release the session lock first (handlers needing DuckDB lock it themselves).
        if !command_catalog::is_db_free(cmd) {
            drop(self.db()?);
        }
        (reg.invoke)(self, args)
    }

    /// DuckDB session lock (poison → plain error; `on_panic` clears poison for the next job).
    pub(crate) fn db(&self) -> Result<std::sync::MutexGuard<'_, DbSession>, RpcError> {
        self.db.lock().map_err(|e| RpcError::internal(e.to_string(), "db_lock"))
    }

    pub(crate) fn matching_cache(
        &self,
    ) -> Result<std::sync::MutexGuard<'_, crate::matching_run_cache::MatchingRunCache>, RpcError> {
        self.matching_run_cache
            .lock()
            .map_err(|_| HostError::internal("matching run cache lock", "cache").into())
    }

    pub(crate) fn preview_cache_get(&self, key: u64) -> Option<Value> {
        self.preview_cache.lock().ok()?.get(key)
    }

    pub(crate) fn preview_cache_put(&self, key: u64, value: Value) {
        if let Ok(mut cache) = self.preview_cache.lock() {
            cache.insert(key, value);
        }
    }

    pub(crate) fn join_progress(&self) -> &Mutex<JoinPrepareProgress> {
        &self.join_prep_progress
    }
}

#[cfg(test)]
mod transport_class_tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    /// `command_catalog::is_db_free` must be true: with the `db` mutex held by another
    /// thread, none of those commands may wait on it (they run on the blocking pool
    /// without queueing behind DuckDB work). Empty args fail fast in arg parsing.
    #[test]
    fn db_free_commands_do_not_wait_on_db() {
        let host = HostState::new().unwrap();
        let guard = host.db.lock().unwrap();
        for c in command_catalog::commands().filter(|c| c.is_db_free()) {
            let (tx, rx) = mpsc::channel();
            let h = Arc::clone(&host);
            let name = c.name;
            std::thread::spawn(move || {
                let _ = h.dispatch(name, serde_json::json!({}));
                let _ = tx.send(());
            });
            rx.recv_timeout(Duration::from_secs(10))
                .unwrap_or_else(|_| panic!("{name} waited on the db lock"));
        }
        drop(guard);
    }
}
