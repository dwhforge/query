//! Small Host wire DTOs referenced by `command_catalog` (ADR-0029 / ADR-0056).
//!
//! `lib.rs` re-exports these; the module file was missing from the tree, which
//! blocked building `dwh-host`. Kept minimal and matching the existing
//! `graph_project` arm and the generated `HostApiInfo` type in `command_catalog`.

use dwh_pipeline::Workspace;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// RPC protocol version for framed JSON-RPC (not project `format_version`).
pub const HOST_RPC_PROTOCOL_VERSION: u32 = 1;

/// Intentionally empty request object (serde default).
#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
pub struct EmptyArgs {}

/// `graph_project` request (pure authoring projection; no DuckDB).
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct GraphProjectArgs {
    pub workspace: Workspace,
    #[serde(default = "default_true")]
    pub include_query_maps: bool,
    #[serde(default)]
    pub reverse_roots: Vec<String>,
    #[serde(default)]
    pub upstream_roots: Vec<String>,
    /// Roots for which schema-basis evidence is computed (strict; per-root ok/error).
    #[serde(default)]
    pub basis_roots: Vec<String>,
}

fn default_true() -> bool {
    true
}

/// `host_api_info` response: lets clients detect an incompatible Host.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct HostApiInfo {
    pub rpc_protocol_version: u32,
    pub api_fingerprint: String,
    pub project_format_version: u32,
    pub commands: Vec<String>,
}
