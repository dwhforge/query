//! Seed ↔ KeyMap sync (ADR-0020): after first export, `seeds/map_*.csv` is SoT.

use crate::emit::{key_map_seed_csv_named, key_map_seed_name};
use crate::export_manifest::{hash_content, load_manifest, manifest_path, ExportManifest};
use crate::model::{KeyMapDef, KeyMapEntry, TransformationStep, Workspace};
use std::fs;
use std::path::Path;

/// Conflict copies live outside dbt resource dirs so `dbt seed` never loads them.
pub const KEYMAP_CONFLICT_DIR: &str = ".dwhforge/keymap-conflicts";

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct KeyMapSyncResult {
    pub updated_maps: usize,
    pub created_maps: usize,
    pub seed_files: Vec<String>,
}

/// Load `seeds/map_*.csv` from an export tree into `workspace.key_maps` and
/// refresh ApplyKeyMap entry snapshots. Seed wins (SoT after first export).
pub fn sync_key_maps_from_export(
    workspace: &mut Workspace,
    export_root: &Path,
) -> Result<KeyMapSyncResult, String> {
    let seeds_dir = export_root.join("seeds");
    if !seeds_dir.is_dir() {
        return Ok(KeyMapSyncResult {
            updated_maps: 0,
            created_maps: 0,
            seed_files: vec![],
        });
    }

    let mut updated = 0usize;
    let mut created = 0usize;
    let mut seed_files = Vec::new();

    let rd = fs::read_dir(&seeds_dir).map_err(|e| format!("read seeds/: {e}"))?;
    for ent in rd {
        let ent = ent.map_err(|e| e.to_string())?;
        let path = ent.path();
        if path.extension().and_then(|e| e.to_str()) != Some("csv") {
            continue;
        }
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        if !stem.starts_with("map_") {
            continue;
        }
        let body = fs::read_to_string(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
        let (from_cols, out_cols, extras) = workspace
            .key_maps
            .iter()
            .find(|m| key_map_seed_name(&m.id) == stem || m.id == stem)
            .map(|m| {
                (
                    m.from_columns_eff(),
                    m.output_columns_eff(),
                    m.stewardship_columns(),
                )
            })
            .unwrap_or_else(|| (vec!["from".into()], vec!["to".into()], vec![]));
        let entries = crate::emit::parse_key_map_seed_csv_outputs(
            &body, &from_cols, &out_cols, &extras,
        )?;
        seed_files.push(format!("seeds/{stem}.csv"));

        let existing = workspace
            .key_maps
            .iter()
            .position(|m| key_map_seed_name(&m.id) == stem || m.id == stem);

        match existing {
            Some(i) => {
                workspace.key_maps[i].entries = entries.clone();
                updated += 1;
                patch_apply_snapshots(workspace, &workspace.key_maps[i].id.clone(), &entries);
            }
            None => {
                let id = stem.clone();
                let mut km = KeyMapDef::new(id.clone(), stem.clone());
                km.entries = entries.clone();
                workspace.key_maps.push(km);
                created += 1;
                patch_apply_snapshots(workspace, &id, &entries);
            }
        }
    }

    Ok(KeyMapSyncResult {
        updated_maps: updated,
        created_maps: created,
        seed_files,
    })
}

fn patch_apply_snapshots(workspace: &mut Workspace, map_id: &str, entries: &[KeyMapEntry]) {
    for q in &mut workspace.queries {
        for step in &mut q.steps {
            if let TransformationStep::ApplyKeyMap {
                map_id: mid,
                entries: step_entries,
                ..
            } = step
            {
                let Ok(mid) = mid.compiler_id() else {
                    continue;
                };
                if mid == map_id || key_map_seed_name(mid) == map_id {
                    *step_entries = entries.to_vec();
                }
            }
        }
    }
}

/// Write one KeyMap to `seeds/map_*.csv` and refresh that path’s hash in the
/// export manifest so the next re-export does not treat it as a foreign edit.
///
/// If the seed was hand-edited (on-disk hash ≠ manifest), refuse and keep both
/// versions: leave the edited file, write incoming to `*.conflict-incoming.csv`.
pub fn push_key_map_to_export(
    export_root: &Path,
    map: &KeyMapDef,
) -> Result<String, String> {
    let seed = key_map_seed_name(&map.id);
    let rel = format!("seeds/{seed}.csv");
    let seeds_dir = export_root.join("seeds");
    fs::create_dir_all(&seeds_dir).map_err(|e| format!("mkdir seeds: {e}"))?;
    let from_cols = map.from_columns_eff();
    let out_cols = map.output_columns_eff();
    let extras = map.stewardship_columns();
    let body =
        crate::emit::key_map_seed_csv_outputs(&map.entries, &from_cols, &out_cols, &extras);
    let path = export_root.join(&rel);

    let previous = if path.is_file() {
        Some(fs::read_to_string(&path).map_err(|e| format!("read {rel}: {e}"))?)
    } else {
        None
    };

    if let (Some(manifest), Some(on_disk)) = (load_manifest(export_root)?, previous.as_ref()) {
        if let Some(expected) = manifest.owned.get(&rel) {
            let actual = hash_content(on_disk);
            if actual != *expected {
                let conflict_dir = export_root.join(KEYMAP_CONFLICT_DIR);
                fs::create_dir_all(&conflict_dir)
                    .map_err(|e| format!("mkdir {KEYMAP_CONFLICT_DIR}: {e}"))?;
                let conflict_rel = format!("{KEYMAP_CONFLICT_DIR}/{seed}.incoming.csv");
                fs::write(export_root.join(&conflict_rel), &body).map_err(|e| {
                    format!("write {conflict_rel}: {e}")
                })?;
                return Err(format!(
                    "seed push refused: {rel} was edited outside the app (hash mismatch). \
                     Incoming rows saved as {conflict_rel} (outside seeds/). Reopen/sync to \
                     pull disk into the editor, or restore the seed and Save again."
                ));
            }
        }
    }

    fs::write(&path, &body).map_err(|e| format!("write {rel}: {e}"))?;

    let new_hash = hash_content(&body);
    let manifest_update = (|| -> Result<(), String> {
        if let Some(mut manifest) = load_manifest(export_root)? {
            manifest.owned.insert(rel.clone(), new_hash.clone());
            write_manifest(export_root, &manifest)
        } else {
            let mut owned = std::collections::BTreeMap::new();
            owned.insert(rel.clone(), new_hash.clone());
            write_manifest(
                export_root,
                &ExportManifest {
                    version: 1,
                    pipeline_name: String::new(),
                    dialect: String::new(),
                    owned,
                },
            )
        }
    })();

    if let Err(e) = manifest_update {
        // Keep seed + manifest consistent: restore previous body if we had one.
        if let Some(prev) = previous {
            let _ = fs::write(&path, prev);
        } else {
            let _ = fs::remove_file(&path);
        }
        return Err(format!("seed written but manifest update failed (restored prior seed): {e}"));
    }

    Ok(rel)
}

/// Delete `seeds/map_*.csv` for a KeyMap and drop it from the export manifest.
/// No-op (Ok(None)) when the seed file is already absent.
/// Call this on KeyMap delete after export — otherwise seed→KeyMap sync recreates the map.
pub fn remove_key_map_from_export(
    export_root: &Path,
    map_id: &str,
) -> Result<Option<String>, String> {
    let seed = key_map_seed_name(map_id);
    let rel = format!("seeds/{seed}.csv");
    let path = export_root.join(&rel);
    let removed_file = if path.is_file() {
        fs::remove_file(&path).map_err(|e| format!("remove {rel}: {e}"))?;
        true
    } else {
        false
    };

    if let Some(mut manifest) = load_manifest(export_root)? {
        if manifest.owned.remove(&rel).is_some() {
            write_manifest(export_root, &manifest)?;
        }
    }

    Ok(if removed_file { Some(rel) } else { None })
}

fn write_manifest(export_root: &Path, manifest: &ExportManifest) -> Result<(), String> {
    let p = manifest_path(export_root);
    let raw = serde_json::to_string_pretty(manifest).map_err(|e| e.to_string())?;
    fs::write(&p, raw).map_err(|e| format!("write {}: {e}", p.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{KeyMapEntry, QueryDef, TransformationStep};
    use std::path::PathBuf;

    #[test]
    fn sync_seed_updates_keymap_and_apply() {
        let dir = tempfile_dir();
        fs::create_dir_all(dir.join("seeds")).unwrap();
        fs::write(
            dir.join("seeds/map_channel.csv"),
            "from,to\nweb,online\napp,mobile\n",
        )
        .unwrap();

        let mut ws = Workspace {
            queries: vec![QueryDef {
                id: "q".into(),
                name: "q".into(),
                steps: vec![TransformationStep::ApplyKeyMap {
                    column: "channel".into(),
                    columns: vec![],
                    output_column: None,
                    output_bindings: vec![],
                    as_of_column: None,
                    map_id: "map_channel".into(),
                    entries: vec![KeyMapEntry {
                        from: "old".into(),
                        to: "x".into(),
                        ..Default::default()
                    }],
                }],
                execution: Default::default(),
            }],
            focus_query_id: "q".into(),
            key_maps: vec![KeyMapDef::new("map_channel", "channel")],
        };

        let r = sync_key_maps_from_export(&mut ws, &dir).unwrap();
        assert_eq!(r.updated_maps, 1);
        assert_eq!(ws.key_maps[0].entries.len(), 2);
        assert_eq!(ws.key_maps[0].entries[0].primary_to(), "online");
        match &ws.queries[0].steps[0] {
            TransformationStep::ApplyKeyMap { entries, .. } => {
                assert_eq!(entries.len(), 2);
            }
            _ => panic!("expected ApplyKeyMap"),
        }
    }

    #[test]
    fn push_refuses_when_seed_hash_diverged_keeps_both() {
        let dir = tempfile_dir();
        fs::create_dir_all(dir.join("seeds")).unwrap();
        let original = "from,to\nwww,web\n";
        fs::write(dir.join("seeds/map_channel.csv"), original).unwrap();
        let mut owned = std::collections::BTreeMap::new();
        owned.insert(
            "seeds/map_channel.csv".into(),
            hash_content(original),
        );
        write_manifest(
            &dir,
            &ExportManifest {
                version: 1,
                pipeline_name: "t".into(),
                dialect: "duckdb".into(),
                owned,
            },
        )
        .unwrap();

        // External edit
        fs::write(
            dir.join("seeds/map_channel.csv"),
            "from,to\nwww,web\nshop,store\n",
        )
        .unwrap();

        let mut map = KeyMapDef::new("map_channel", "channel");
        map.entries = vec![KeyMapEntry {
            from: "www".into(),
            to: "online".into(),
            ..Default::default()
        }];
        let err = push_key_map_to_export(&dir, &map).unwrap_err();
        assert!(err.contains("refused"), "{err}");
        assert!(
            dir.join(".dwhforge/keymap-conflicts/map_channel.incoming.csv")
                .is_file(),
            "conflict must live outside seeds/"
        );
        assert!(
            !dir.join("seeds/map_channel.conflict-incoming.csv").exists(),
            "must not drop conflict CSV into seeds/ (dbt would load it)"
        );
        // Original (hand-edited) file preserved
        let kept = fs::read_to_string(dir.join("seeds/map_channel.csv")).unwrap();
        assert!(kept.contains("shop"));
    }

    #[test]
    fn remove_seed_stops_sync_recreate() {
        let dir = tempfile_dir();
        fs::create_dir_all(dir.join("seeds")).unwrap();
        fs::write(
            dir.join("seeds/map_channel.csv"),
            "from,to\nweb,online\n",
        )
        .unwrap();
        let mut owned = std::collections::BTreeMap::new();
        owned.insert(
            "seeds/map_channel.csv".into(),
            hash_content("from,to\nweb,online\n"),
        );
        write_manifest(
            &dir,
            &ExportManifest {
                version: 1,
                pipeline_name: "t".into(),
                dialect: "duckdb".into(),
                owned,
            },
        )
        .unwrap();

        let removed = remove_key_map_from_export(&dir, "map_channel").unwrap();
        assert_eq!(removed.as_deref(), Some("seeds/map_channel.csv"));
        assert!(!dir.join("seeds/map_channel.csv").exists());
        let manifest = load_manifest(&dir).unwrap().unwrap();
        assert!(!manifest.owned.contains_key("seeds/map_channel.csv"));

        let mut ws = Workspace {
            queries: vec![],
            focus_query_id: String::new(),
            key_maps: vec![],
        };
        let r = sync_key_maps_from_export(&mut ws, &dir).unwrap();
        assert_eq!(r.created_maps, 0);
        assert!(ws.key_maps.is_empty());
    }

    #[test]
    fn leading_zero_seed_roundtrip() {
        use crate::emit::parse_key_map_seed_csv;
        let body = key_map_seed_csv_named(
            &[KeyMapEntry {
                from: "001".into(),
                to: "online".into(),
                ..Default::default()
            }],
            "from",
            "to",
        );
        let back = parse_key_map_seed_csv(&body).unwrap();
        assert_eq!(back[0].from_parts_eff()[0], "001");
    }

    #[test]
    fn csv_roundtrip_preserves_newline_in_field() {
        use crate::emit::{key_map_seed_csv, parse_key_map_seed_csv};
        let entries = vec![KeyMapEntry {
            from: "a\nb".into(),
            to: "x".into(),
            ..Default::default()
        }];
        let body = key_map_seed_csv(&entries);
        let back = parse_key_map_seed_csv(&body).unwrap();
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].from_parts_eff()[0], "a\nb");
        assert_eq!(back[0].primary_to(), "x");
    }

    #[test]
    fn push_and_sync_preserve_multi_outputs() {
        let dir = tempfile_dir();
        let mut map = KeyMapDef::new("sku_pv", "sku");
        map.output_columns = vec!["product_id".into(), "variant_code".into()];
        map.entries = vec![KeyMapEntry::parts_multi(
            vec!["X1".into()],
            vec!["P1".into(), "BLUE-M".into()],
        )];
        push_key_map_to_export(&dir, &map).unwrap();
        let on_disk = fs::read_to_string(dir.join("seeds/map_sku_pv.csv")).unwrap();
        assert!(
            on_disk.contains("product_id") && on_disk.contains("variant_code") && on_disk.contains("BLUE-M"),
            "{on_disk}"
        );
        // Simulate Save after Export: push again must not drop the second output.
        map.entries[0] = KeyMapEntry::parts_multi(
            vec!["X1".into()],
            vec!["P1".into(), "RED-L".into()],
        );
        push_key_map_to_export(&dir, &map).unwrap();
        let mut ws = Workspace {
            queries: vec![],
            focus_query_id: String::new(),
            key_maps: vec![map.clone()],
        };
        sync_key_maps_from_export(&mut ws, &dir).unwrap();
        assert_eq!(
            ws.key_maps[0].entries[0].output_values_eff(),
            vec!["P1".to_string(), "RED-L".to_string()]
        );
        let _ = fs::remove_dir_all(&dir);
    }

    fn tempfile_dir() -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "dwh-keymap-sync-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&p).unwrap();
        p
    }
}
