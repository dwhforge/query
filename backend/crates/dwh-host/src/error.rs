//! Structured host errors for IPC (ADR-0029).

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
    fn bare_strings_always_carry_a_kind() {
        let cancelled = RpcError::from(dwh_engine::PREVIEW_CANCELLED_MESSAGE);
        assert!(matches!(cancelled.detail(), HostError::Cancelled { .. }));

        for m in [
            "refused: KeyMap row 1 changed concurrently",
            "seed push refused: x (hash mismatch)",
            "postgres table changed concurrently",
        ] {
            let e = RpcError::from(m.to_string());
            assert!(matches!(e.detail(), HostError::Conflict { .. }), "{m}");
            assert_eq!(e.message(), m);
        }

        let other = RpcError::from("Catalog Error: no such table".to_string());
        assert!(matches!(other.detail(), HostError::Internal { .. }));
        assert_eq!(other.message(), "Catalog Error: no such table");
        assert_eq!(other.detail().to_json_value()["kind"], "internal");
    }
}

/// Dispatch failure: always a structured [HostError] (X-025 closed).
///
/// There is deliberately no `From<String>` / `From<&str>`: every failure that crosses the
/// Host boundary must choose a `HostError` kind, so TypeScript never sees a kind-less error.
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

    pub fn internal(message: impl Into<String>, correlation_id: impl Into<String>) -> Self {
        Self(HostError::internal(message, correlation_id))
    }
}

impl From<HostError> for RpcError {
    fn from(value: HostError) -> Self {
        Self(value)
    }
}

/// Correlation id of an `Internal` error minted from an untyped engine/pipeline string.
/// Its legacy string omits the `(id=…)` suffix so the engine's user-facing text is preserved.
pub const UNTYPED_CORRELATION_ID: &str = "untyped";

/// Engine/pipeline write refusals that are optimistic-concurrency / external-edit conflicts
/// (stale-revision transport = `Conflict`, no separate kind).
pub fn is_engine_conflict_message(message: &str) -> bool {
    message.contains("refused:")
        || message.contains("concurrently")
        || message.contains("hash mismatch")
}

/// The single boundary where engine/pipeline `String` errors (`Result<_, String>` crates)
/// enter the typed Host error space. Known engine signals are mapped to their kind; anything
/// else is `Internal` — a bare string never reaches TypeScript without a `kind` (X-025).
/// Handlers that know better (bad args, missing resources) must build a `HostError` directly.
fn classify_untyped(message: String) -> HostError {
    if message == dwh_engine::PREVIEW_CANCELLED_MESSAGE {
        HostError::cancelled(message)
    } else if is_engine_conflict_message(&message) {
        HostError::conflict(message)
    } else {
        HostError::internal(message, UNTYPED_CORRELATION_ID)
    }
}

impl From<String> for RpcError {
    fn from(value: String) -> Self {
        Self(classify_untyped(value))
    }
}

impl From<&str> for RpcError {
    fn from(value: &str) -> Self {
        Self(classify_untyped(value.to_string()))
    }
}

impl std::fmt::Display for RpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message())
    }
}
