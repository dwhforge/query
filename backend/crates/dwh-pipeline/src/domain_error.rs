//! Typed domain failures (ADR-0056). Kind is separate from message text so Host
//! classification never depends on wording, prefixes, or locale.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// Semantic category of a domain/engine failure. Transport maps this 1:1 onto
/// [`HostError`] kinds — changing the message must not change the kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum DomainErrorKind {
    Validation,
    Conflict,
    NotFound,
    PermissionDenied,
    Unsupported,
    Cancelled,
    Internal,
}

/// Authoritative domain/engine error: kind + human message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DomainError {
    pub kind: DomainErrorKind,
    pub message: String,
}

impl DomainError {
    pub fn validation(message: impl Into<String>) -> Self {
        Self {
            kind: DomainErrorKind::Validation,
            message: message.into(),
        }
    }

    pub fn conflict(message: impl Into<String>) -> Self {
        Self {
            kind: DomainErrorKind::Conflict,
            message: message.into(),
        }
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self {
            kind: DomainErrorKind::NotFound,
            message: message.into(),
        }
    }

    pub fn permission_denied(message: impl Into<String>) -> Self {
        Self {
            kind: DomainErrorKind::PermissionDenied,
            message: message.into(),
        }
    }

    pub fn unsupported(message: impl Into<String>) -> Self {
        Self {
            kind: DomainErrorKind::Unsupported,
            message: message.into(),
        }
    }

    pub fn cancelled(message: impl Into<String>) -> Self {
        Self {
            kind: DomainErrorKind::Cancelled,
            message: message.into(),
        }
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self {
            kind: DomainErrorKind::Internal,
            message: message.into(),
        }
    }

    pub fn kind(&self) -> DomainErrorKind {
        self.kind
    }

    pub fn message(&self) -> &str {
        &self.message
    }
}

impl std::fmt::Display for DomainError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for DomainError {}

/// Map an I/O or serde failure that is not a domain conflict into Internal.
impl From<std::io::Error> for DomainError {
    fn from(value: std::io::Error) -> Self {
        Self::internal(value.to_string())
    }
}

/// Escape hatch for residual `String`/`&str` domain paths that have not yet been
/// migrated to an explicit constructor. Always **Internal** — never Conflict —
/// so Host cannot mis-classify by message text. Prefer `conflict` / `validation`
/// at the raising site.
impl From<String> for DomainError {
    fn from(value: String) -> Self {
        Self::internal(value)
    }
}

impl From<&str> for DomainError {
    fn from(value: &str) -> Self {
        Self::internal(value.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_is_independent_of_message_text() {
        let a = DomainError::conflict("refused: row changed concurrently");
        let b = DomainError::conflict("totally different wording");
        assert_eq!(a.kind(), b.kind());
        assert_eq!(a.kind(), DomainErrorKind::Conflict);
        let v = DomainError::validation("refused: looks like conflict but is validation");
        assert_eq!(v.kind(), DomainErrorKind::Validation);
    }
}
