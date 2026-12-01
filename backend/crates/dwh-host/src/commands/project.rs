//! Project persistence commands (ADR-0013 / ADR-0030 / ADR-0032 / ADR-0029).
//! Session path lives on [`ProjectContext`], never on the document [`Project`] (ADR-0056 Phase 1a).

use crate::error::{HostError, RpcError};
use crate::secrets_io;
use dwh_pipeline::Project;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Host session composition: durable document + open-file path (ADR-0056 Phase 1a / X-022).
/// Owned by Host (IPC/session), not by the pipeline document model.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, TS)]
#[serde(rename_all = "camelCase")]
pub struct ProjectContext {
    pub project: Project,
    /// Absolute path of the open project file. Absent for unsaved / lab documents.
    #[serde(default)]
    #[ts(optional)]
    pub root_path: Option<String>,
}

impl ProjectContext {
    pub fn with_path(project: Project, root_path: impl Into<Option<String>>) -> Self {
        Self {
            project,
            root_path: root_path.into(),
        }
    }
}

/// IPC args for `save_project` (ADR-0029 wire DTO).
#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[serde(rename_all = "camelCase")]
pub struct SaveProjectArgs {
    pub path: String,
    /// Full project document (path-free; ADR-0056 Phase 1a).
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

pub fn save_project(args: SaveProjectArgs) -> Result<ProjectContext, RpcError> {
    let project = secrets_io::save_project_with_secrets(&args.path, &args.project)
        .map_err(|e| RpcError::from(HostError::validation(format!("Failed to save project: {e}"))))?;
    Ok(ProjectContext::with_path(project, Some(args.path)))
}

pub fn load_project(args: LoadProjectArgs) -> Result<(ProjectContext, bool), RpcError> {
    let project = secrets_io::load_project_with_secrets(&args.path).map_err(|e| {
        use dwh_pipeline::DomainErrorKind;
        match e.kind() {
            DomainErrorKind::Unsupported => RpcError::from(e),
            DomainErrorKind::Validation => {
                HostError::validation(format!("Failed to load project: {}", e.message())).into()
            }
            _ => RpcError::from(e),
        }
    })?;
    let remember = args.remember.unwrap_or(false);
    Ok((
        ProjectContext::with_path(project, Some(args.path.clone())),
        remember,
    ))
}
