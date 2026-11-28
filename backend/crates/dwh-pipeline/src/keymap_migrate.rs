//! Migration-only KeyMap shapes (pre–format v6 dual fields).
//!
//! Not exported from the crate root and **not** `ts_rs::TS` — never appear on
//! generated contracts. Used solely by `migrate_v5_to_v6` / JSON fold helpers.

use crate::model::{
    default_from_col, default_to_col, KeyMapAuthoringContext, KeyMapDef, KeyMapEntry, KeyMapStorage,
    KeyMapTimeMode,
};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Deserialize, Debug, Clone, Default)]
pub(crate) struct LegacyKeyMapEntry {
    #[serde(default)]
    pub from: String,
    #[serde(default)]
    pub from_parts: Vec<String>,
    #[serde(default)]
    pub to: String,
    #[serde(default)]
    pub output_values: Vec<String>,
    #[serde(default)]
    pub attrs: BTreeMap<String, String>,
}

#[derive(Deserialize, Debug, Clone)]
pub(crate) struct LegacyKeyMapDef {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub entries: Vec<LegacyKeyMapEntry>,
    #[serde(default)]
    pub storage: KeyMapStorage,
    #[serde(default)]
    pub from_column: String,
    #[serde(default)]
    pub from_columns: Vec<String>,
    #[serde(default)]
    pub to_column: String,
    #[serde(default)]
    pub output_columns: Vec<String>,
    #[serde(default)]
    pub editable_columns: Vec<String>,
    #[serde(default)]
    pub time_mode: KeyMapTimeMode,
    #[serde(default)]
    pub valid_from_column: Option<String>,
    #[serde(default)]
    pub valid_to_column: Option<String>,
    #[serde(default)]
    pub authoring_context: Option<LegacyAuthoringContext>,
}

#[derive(Deserialize, Debug, Clone, Default)]
pub(crate) struct LegacyAuthoringContext {
    pub source_query_id: String,
    #[serde(default)]
    pub source_columns: Vec<String>,
    pub target_query_id: String,
    #[serde(default)]
    pub target_column: String,
    #[serde(default)]
    pub target_columns: Vec<String>,
}

fn fold_from_columns(from_columns: &[String], from_column: &str) -> Vec<String> {
    if !from_columns.is_empty() {
        from_columns.to_vec()
    } else if !from_column.trim().is_empty() {
        vec![from_column.to_string()]
    } else {
        vec![default_from_col()]
    }
}

fn fold_output_columns(output_columns: &[String], to_column: &str) -> Vec<String> {
    if !output_columns.is_empty() {
        let only_default_to = output_columns.len() == 1
            && output_columns[0].eq_ignore_ascii_case("to");
        let to = to_column.trim();
        if only_default_to && !to.is_empty() && !to.eq_ignore_ascii_case("to") {
            return vec![to.to_string()];
        }
        output_columns.to_vec()
    } else if !to_column.trim().is_empty() {
        vec![to_column.to_string()]
    } else {
        vec![default_to_col()]
    }
}

fn fold_entry(e: LegacyKeyMapEntry) -> KeyMapEntry {
    let from_parts = if !e.from_parts.is_empty() {
        e.from_parts
    } else if !e.from.trim().is_empty() {
        vec![e.from]
    } else {
        vec![]
    };
    let output_values = if !e.output_values.is_empty() {
        e.output_values
    } else if !e.to.is_empty() {
        vec![e.to]
    } else {
        vec![]
    };
    KeyMapEntry {
        from_parts,
        output_values,
        attrs: e.attrs,
    }
}

fn fold_authoring(legacy: LegacyAuthoringContext) -> KeyMapAuthoringContext {
    let target_columns = if !legacy.target_columns.is_empty() {
        legacy.target_columns
    } else if !legacy.target_column.trim().is_empty() {
        vec![legacy.target_column]
    } else {
        vec![]
    };
    KeyMapAuthoringContext {
        source_query_id: legacy.source_query_id,
        source_columns: legacy.source_columns,
        target_query_id: legacy.target_query_id,
        target_columns,
    }
}

/// Collapse dual KeyMap fields into the canonical runtime model (v5→v6 semantics).
pub(crate) fn fold_legacy_keymap(legacy: LegacyKeyMapDef) -> KeyMapDef {
    KeyMapDef {
        id: legacy.id,
        name: legacy.name,
        entries: legacy.entries.into_iter().map(fold_entry).collect(),
        storage: legacy.storage,
        from_columns: fold_from_columns(&legacy.from_columns, &legacy.from_column),
        output_columns: fold_output_columns(&legacy.output_columns, &legacy.to_column),
        editable_columns: legacy.editable_columns,
        time_mode: legacy.time_mode,
        valid_from_column: legacy.valid_from_column,
        valid_to_column: legacy.valid_to_column,
        authoring_context: legacy.authoring_context.map(fold_authoring),
    }
}

pub(crate) fn fold_legacy_entry_value(v: serde_json::Value) -> Result<KeyMapEntry, String> {
    let legacy: LegacyKeyMapEntry = serde_json::from_value(v)
        .map_err(|e| format!("legacy KeyMapEntry: {e}"))?;
    Ok(fold_entry(legacy))
}

pub(crate) fn fold_legacy_keymap_value(v: serde_json::Value) -> Result<KeyMapDef, String> {
    let legacy: LegacyKeyMapDef =
        serde_json::from_value(v).map_err(|e| format!("legacy KeyMapDef: {e}"))?;
    Ok(fold_legacy_keymap(legacy))
}
