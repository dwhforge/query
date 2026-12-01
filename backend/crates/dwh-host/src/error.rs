//! Structured host errors for IPC (ADR-0029).

use dwh_pipeline::{DomainError, DomainErrorKind};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Typed failure returned by host commands (JSON over IPC).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[ts(tag = "kind")]
///
/// Stale-revision / optimistic-concurrency failures are `Conflict` (documented choice:
/// there is no separate `StaleRevision` kind). Domain-level stale results of `query_edit`
/// are typed `QueryEditErrorCode::StaleQuery` results, not transport errors.
pub enum HostError {
    Validation { message: String },
    Conflict { message: String },
    NotFound { message: String },
    PermissionDenied { message: String },
    Unsupported { message: String },
    Cancelled { message: String },
    Internal {
        message: String,
        correlation_id: String,
    },
}

impl HostError {
    pub fn validation(message: impl Into<String>) -> Self {
        Self::Validation {
            message: message.into(),
        }
    }

    pub fn conflict(message: impl Into<String>) -> Self {
        Self::Conflict {
            message: message.into(),
        }
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::NotFound {
            message: message.into(),
        }
    }

    pub fn permission_denied(message: impl Into<String>) -> Self {
        Self::PermissionDenied {
            message: message.into(),
        }
    }

    pub fn unsupported(message: impl Into<String>) -> Self {
        Self::Unsupported {
            message: message.into(),
        }
    }

    pub fn cancelled(message: impl Into<String>) -> Self {
        Self::Cancelled {
            message: message.into(),
        }
    }

    pub fn internal(message: impl Into<String>, correlation_id: impl Into<String>) -> Self {
        Self::Internal {
            message: message.into(),
            correlation_id: correlation_id.into(),
        }
    }

    /// Legacy string form for IPC paths that still expect `Err(String)`.
    pub fn to_legacy_string(&self) -> String {
        match self {
            Self::Validation { message }
            | Self::Conflict { message }
            | Self::NotFound { message }
            | Self::PermissionDenied { message }
            | Self::Unsupported { message }
            | Self::Cancelled { message } => message.clone(),
            Self::Internal {
                message,
                correlation_id,
            } if correlation_id == UNTYPED_CORRELATION_ID => message.clone(),
            Self::Internal {
                message,
                correlation_id,
            } => format!("{message} (id={correlation_id})"),
        }
    }

    pub fn to_json_value(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or_else(|_| {
            serde_json::json!({ "kind": "internal", "message": "serialize HostError failed", "correlation_id": "n/a" })
        })
    }
}

impl std::fmt::Display for HostError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.to_legacy_string())
    }
}

impl std::error::Error for HostError {}

impl From<DomainError> for HostError {
    fn from(value: DomainError) -> Self {
        match value.kind() {
            DomainErrorKind::Validation => Self::validation(value.message),
            DomainErrorKind::Conflict => Self::conflict(value.message),
            DomainErrorKind::NotFound => Self::not_found(value.message),
            DomainErrorKind::PermissionDenied => Self::permission_denied(value.message),
            DomainErrorKind::Unsupported => Self::unsupported(value.message),
            DomainErrorKind::Cancelled => Self::cancelled(value.message),
            DomainErrorKind::Internal => Self::internal(value.message, UNTYPED_CORRELATION_ID),
        }
    }
}

/// Dispatch failure: always a structured [HostError] (X-025 closed).
///
/// Prefer [`DomainError`] / explicit constructors. Residual `From<String>` always yields
/// **Internal** — never Conflict/Validation by message wording.
#[derive(Debug, Clone)]
pub struct RpcError(HostError);

impl RpcError {
    pub fn message(&self) -> String {
        self.0.to_legacy_string()
    }

    pub fn detail(&self) -> &HostError {
        &self.0
    }

    pub fn into_detail(self) -> HostError {
        self.0
    }

    pub fn validation(message: impl Into<String>) -> Self {
        Self(HostError::validation(message))
    }

    pub fn conflict(message: impl Into<String>) -> Self {
        Self(HostError::conflict(message))
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self(HostError::not_found(message))
    }

    pub fn unsupported(message: impl Into<String>) -> Self {
        Self(HostError::unsupported(message))
    }

    pub fn cancelled(message: impl Into<String>) -> Self {
        Self(HostError::cancelled(message))
    }

    pub fn internal(message: impl Into<String>, correlation_id: impl Into<String>) -> Self {
        Self(HostError::internal(message, correlation_id))
    }

    /// Map a DuckDB/preview engine `String` that may be the cancel sentinel.
    /// Cancel is recognized only by identity with [`dwh_engine::PREVIEW_CANCELLED_MESSAGE`],
    /// never by substring/regex on arbitrary wording.
    pub fn from_preview_engine(message: String) -> Self {
        if message == dwh_engine::PREVIEW_CANCELLED_MESSAGE {
            Self::cancelled(message)
        } else {
            Self::internal(message, UNTYPED_CORRELATION_ID)
        }
    }
}

impl From<HostError> for RpcError {
    fn from(value: HostError) -> Self {
        Self(value)
    }
}

impl From<DomainError> for RpcError {
    fn from(value: DomainError) -> Self {
        Self(HostError::from(value))
    }
}

/// Residual engine/pipeline `String` errors: always Internal.
/// Conflict / Cancelled / Validation must be raised as [`DomainError`] (or
/// [`RpcError::from_preview_engine`] for the cancel sentinel). Message text is never
/// inspected to choose a kind.
impl From<String> for RpcError {
    fn from(value: String) -> Self {
        Self::internal(value, UNTYPED_CORRELATION_ID)
    }
}

impl From<&str> for RpcError {
    fn from(value: &str) -> Self {
        Self::internal(value.to_string(), UNTYPED_CORRELATION_ID)
    }
}

/// Correlation id of an `Internal` error minted from an untyped residual string.
/// Its legacy string omits the `(id=…)` suffix so engine user-facing text is preserved.
pub const UNTYPED_CORRELATION_ID: &str = "untyped";

impl std::fmt::Display for RpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_error_json_tagged() {
        let e = HostError::validation("bad check");
        let v = serde_json::to_value(&e).unwrap();
        assert_eq!(v["kind"], "validation");
        assert_eq!(v["message"], "bad check");
        let back: HostError = serde_json::from_value(v).unwrap();
        assert_eq!(back, e);
    }

    #[test]
    fn not_found_and_permission_denied_round_trip() {
        for (e, kind) in [
            (HostError::not_found("no such project"), "not_found"),
            (HostError::permission_denied("read-only"), "permission_denied"),
        ] {
            let v = serde_json::to_value(&e).unwrap();
            assert_eq!(v["kind"], kind);
            assert_eq!(serde_json::from_value::<HostError>(v).unwrap(), e);
        }
    }

    #[test]
    fn domain_error_kind_maps_independently_of_message() {
        let conflict = RpcError::from(DomainError::conflict("totally different wording"));
        assert!(matches!(conflict.detail(), HostError::Conflict { .. }));
        assert_eq!(conflict.message(), "totally different wording");

        let validation =
            RpcError::from(DomainError::validation("refused: looks like a conflict text"));
        assert!(matches!(validation.detail(), HostError::Validation { .. }));

        let cancelled = RpcError::from_preview_engine(dwh_engine::PREVIEW_CANCELLED_MESSAGE.into());
        assert!(matches!(cancelled.detail(), HostError::Cancelled { .. }));

        let other = RpcError::from_preview_engine("Catalog Error: no such table".into());
        assert!(matches!(other.detail(), HostError::Internal { .. }));
        assert_eq!(other.message(), "Catalog Error: no such table");
    }

    #[test]
    fn keymap_conflict_domain_error_is_conflict() {
        let e = DomainError::conflict("refused: KeyMap row 1 changed concurrently");
        let rpc = RpcError::from(e);
        assert!(matches!(rpc.detail(), HostError::Conflict { .. }));
    }

    #[test]
    fn residual_string_is_internal_never_classified_by_wording() {
        let rpc = RpcError::from("refused: looks like Conflict".to_string());
        assert!(
            matches!(rpc.detail(), HostError::Internal { .. }),
            "String must not become Conflict via wording"
        );
        let rpc2 = RpcError::from("cancelled by user");
        assert!(matches!(rpc2.detail(), HostError::Internal { .. }));
    }

    #[test]
    fn join_changed_tuple_conflict_preserves_kind() {
        let e = DomainError::conflict("Join changed. Reopen Suggest Right before adding a Mapping.");
        let rpc = RpcError::from(e);
        assert!(matches!(rpc.detail(), HostError::Conflict { message } if message.contains("Join changed")));
    }
}
