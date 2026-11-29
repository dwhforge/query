/**
 * KeyMap dirty-delta shapes — re-export Rust-generated contracts (ADR-0056 Z1).
 * No parallel Application draft types; editor may use Partial locally if needed.
 *
 * Row identity is Rust `KeyMapRowId` (`fromParts` + optional `validFrom` for range SCD);
 * `deleted` and baselines carry it flat. Rust (`validate_mapping_delta`) is authoritative.
 */
import type { KeyMapDef, KeyMapEntry, KeyMapDirtyDelta, KeyMapRowId } from "@dwhforge/contracts";

export type {
  KeyMapDirtyBaseline,
  KeyMapDirtyDelta,
  KeyMapRowId,
} from "@dwhforge/contracts";

type RangeMeta = Pick<KeyMapDef, "time_mode" | "valid_from_column">;

/**
 * Draft helper: the `validFrom` identity component for `entry` (range SCD only).
 * Producers spread this into baselines / deletes; Rust refuses malformed identities.
 */
export function validFromIdentity(
  entry: Pick<KeyMapEntry, "attrs">,
  map: RangeMeta,
): { validFrom?: string } {
  if (map.time_mode !== "range_scd") return {};
  const col = map.valid_from_column?.trim() || "valid_from";
  const vf = (entry.attrs?.[col] ?? "").trim();
  return vf ? { validFrom: vf } : {};
}

/** Local editor index only; the generated row-id fields are sent to Rust for validation. */
export function keyMapRowIdentityKey(id: KeyMapRowId): string {
  return JSON.stringify([id.fromParts.map(p => p.trim()), id.validFrom?.trim() || null]);
}

export function dirtyDeltaHasChanges(delta: KeyMapDirtyDelta | null | undefined): boolean {
  return Boolean(delta && (delta.upserts.length || delta.deleted?.length));
}
