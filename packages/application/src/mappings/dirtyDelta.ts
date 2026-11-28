/**
 * Application KeyMap dirty-delta draft shapes (ADR-0022 / ADR-0029).
 *
 * Field names already match the camelCase Host wire. For Host RPC, convert with
 * `toWireKeyMapDirtyDelta` / `keyMapWhArgs` — do not assert Application drafts
 * as `@dwhforge/contracts` types (ADR-0056 Phase 0.1).
 */

import type { KeyMapEntry } from "../models/pipeline";

/** Warehouse snapshot at first local edit of a From key (ADR-0022 row-level concurrency). */
export type KeyMapDirtyBaseline = {
  fromParts: string[];
  /** false = row must be absent (insert). */
  existed: boolean;
  /** First output value (legacy single-To; ADR-0037 keeps for back-compat). */
  to: string;
  /** Output column name → value at baseline (ADR-0037). */
  outputs?: Record<string, string>;
  /**
   * Editable attrs at baseline. `null` ≡ SQL NULL; `""` ≡ empty string.
   * All editable columns should be present when known.
   */
  attrs?: Record<string, string | null>;
};

export type KeyMapDirtyDelta = {
  upserts: KeyMapEntry[];
  /** Arity-1 deletes (back-compat). Prefer `deletedFromParts`. */
  deletedFroms: string[];
  /** From-tuple deletes (ADR-0024). */
  deletedFromParts?: string[][];
  /** Per-From baselines frozen until Save (page navigation must not refresh). */
  baselines?: KeyMapDirtyBaseline[];
};
