//! Compile-time TypeScript wire names for Host RPC DTOs (ADR-0029 / ADR-0056).
//!
//! Every registered command request/response type implements [`TsWire`]. The
//! command registry reads `TS_NAME` from the Rust type — so a handler that returns
//! `MatchingCandidate` cannot be declared as `"MatchingRetrieveResult"` without a
//! compile error (the catalog string is not independently maintained).

/// Public wire type with a stable TypeScript name used in `commands.ts` / fingerprinting.
pub trait TsWire {
    /// Generated / catalog TypeScript type expression (`MatchingCandidate`, `boolean`,
    /// `MatchingCheckpoint[]`, …).
    const TS_NAME: &'static str;
}

/// Declare `TsWire` for a concrete DTO or builtin alias.
#[macro_export]
macro_rules! ts_wire {
    ($ty:ty, $name:literal) => {
        impl $crate::ts_wire::TsWire for $ty {
            const TS_NAME: &'static str = $name;
        }
    };
}

/// Declare `TsWire` for types whose generated TypeScript name equals the Rust identifier
/// (the ts-rs default). The ident must be in scope, so a rename on either side breaks the
/// build instead of silently drifting from the catalog.
#[macro_export]
macro_rules! ts_wire_idents {
    ($($id:ident),+ $(,)?) => {
        $(
            impl $crate::ts_wire::TsWire for $id {
                const TS_NAME: &'static str = stringify!($id);
            }
        )+
    };
}

ts_wire!((), "null");
ts_wire!(bool, "boolean");
ts_wire!(String, "string");
ts_wire!(serde_json::Value, "JsonValue");

impl TsWire for Option<String> {
    const TS_NAME: &'static str = "string | null";
}
