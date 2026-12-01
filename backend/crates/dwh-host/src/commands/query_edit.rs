//! `query_edit` Host command (ADR-0056 Phase C, ADR-0032).
//!
//! Domain semantics live in `dwh_pipeline::query_edit`. This handler is transport only:
//! decode typed args, call the pure domain entry, encode the typed response.
//! Pure domain mutation — it MUST NOT take the DuckDB lock.

use crate::error::RpcError;
use dwh_pipeline::{query_edit, QueryEditArgs, QueryEditResponse};

pub fn handle(args: QueryEditArgs) -> Result<QueryEditResponse, RpcError> {
    Ok(query_edit(args))
}

#[cfg(test)]
mod tests {
    use crate::error::{HostError, RpcError};
    use serde_json::{json, Value};

    fn handle(args: Value) -> Result<Value, RpcError> {
        let a = serde_json::from_value(args).map_err(|e| RpcError::from(HostError::validation(e.to_string())))?;
        Ok(serde_json::to_value(super::handle(a)?).unwrap())
    }

    fn project() -> Value {
        json!({
            "format_version": 6, "id": "p", "name": "P", "project_uid": "u",
            "workspace": { "focus_query_id": "a", "key_maps": [], "queries": [
                { "id": "a", "name": "A", "steps": [
                    { "type": "LoadCsv", "payload": { "path": "/a.csv" } } ] },
                { "id": "b", "name": "B", "steps": [
                    { "type": "LoadCsv", "payload": { "path": "/b.csv" } } ] },
            ] },
        })
    }

    #[test]
    fn dispatches_typed_edit_and_rejects_self_join() {
        let ok = handle(json!({
            "project": project(),
            "op": { "op": "applyJoin", "queryId": "a", "right": "b", "pairs": [] },
        }))
        .unwrap();
        assert_eq!(ok["kind"], "edit");
        assert_eq!(ok["ok"], true);
        let bad = handle(json!({
            "project": project(),
            "op": { "op": "applyJoin", "queryId": "a", "right": "a", "pairs": [] },
        }))
        .unwrap();
        assert_eq!(bad["ok"], false);
        assert_eq!(bad["error"]["code"], "self_join");
        assert!(handle(json!({ "project": project(), "op": { "op": "nope" } })).is_err());
        let rev = handle(json!({ "project": project(), "op": { "op": "revision", "queryId": "a" } })).unwrap();
        assert_eq!(rev["kind"], "revision");
        assert!(rev["revision"].is_string());
        let none = handle(json!({ "project": project(), "op": { "op": "revision", "queryId": "zz" } })).unwrap();
        assert!(none["revision"].is_null());
        match handle(json!({ "project": project(), "op": { "op": "nope" } })) {
            Err(e) => assert!(matches!(e.detail(), HostError::Validation { .. })),
            Ok(_) => panic!("unknown op must fail"),
        }
    }
}
