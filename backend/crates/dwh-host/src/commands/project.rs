//! Project persistence commands (ADR-0013 / ADR-0030 / ADR-0032 / ADR-0029).

use crate::error::{HostError, RpcError};
use crate::secrets_io;
use dwh_pipeline::Project;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

/// Serialize a Project for Host IPC: document Serde still skips `root_path` on
/// disk, but session responses reinject the runtime path so clients need not
/// pathHint-overlay after load/save (ADR-0056 Z4 / X-022).
pub fn project_to_ipc_value(project: &Project) -> Result<Value, RpcError> {
    let mut value = serde_json::to_value(project).map_err(|e| RpcError::from(e.to_string()))?;
    if let Some(path) = project.root_path.as_ref() {
        if let Some(obj) = value.as_object_mut() {
            obj.insert("root_path".into(), Value::String(path.clone()));
        }
    }
    Ok(value)
}

/// IPC args for `save_project` (ADR-0029 wire DTO).
#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct SaveProjectArgs {
    pub path: String,
    /// Full project document (ADR-0056 Phase 0: strong `Project` wire type from pipeline).
    pub project: Project,
}

/// IPC args for `load_project` (ADR-0029 wire DTO).
#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct LoadProjectArgs {
    pub path: String,
    /// When true, update last-opened session path (Open / Restore). Peek loads stay false.
    #[serde(default)]
    #[ts(optional)]
    pub remember: Option<bool>,
}

pub fn save_project(args: SaveProjectArgs) -> Result<Project, RpcError> {
    secrets_io::save_project_with_secrets(&args.path, &args.project).map_err(|e| {
        HostError::validation(format!("Failed to save project: {e}")).into()
    })
}

pub fn load_project(args: LoadProjectArgs) -> Result<(Project, bool), RpcError> {
    let mut project = secrets_io::load_project_with_secrets(&args.path).map_err(|e| {
        if e.contains("Unsupported project format_version") {
            HostError::unsupported(e)
        } else {
            HostError::validation(format!("Failed to load project: {e}"))
        }
    })?;
    project.root_path = Some(args.path.clone());
    let remember = args.remember.unwrap_or(false);
    Ok((project, remember))
}
