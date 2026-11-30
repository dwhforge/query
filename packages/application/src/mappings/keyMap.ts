import { DEFAULT_KEY_MAP_SKELETON } from "@dwhforge/contracts";
import type {
  ApplyKeyMapOutputBinding,
  ConnectionDef,
  KeyMapDef,
  KeyMapEntry,
  NormalizeOp,
  Project,
  SourceDef,
  TransformationStep,
  Workspace,
} from "../models/pipeline";
import { slugify } from "../models/pipeline";

export type ApplySide = "left" | "right" | "both";


/** From columns — canonical `from_columns` only (ADR-0057). */
export function fromColumnsEff(map: KeyMapDef): string[] {
  return map.from_columns?.length ? map.from_columns : ["from"];
}

/** Output columns — canonical `output_columns` only (ADR-0057). */
export function outputColumnsEff(map: KeyMapDef): string[] {
  return map.output_columns?.length ? map.output_columns : ["to"];
}

/** From parts — canonical `from_parts` only. */
export function fromPartsEff(e: KeyMapEntry): string[] {
  return e.from_parts?.length ? e.from_parts : [];
}

/** Output values — canonical `output_values` only. */
export function outputValuesEff(e: KeyMapEntry): string[] {
  return e.output_values?.length ? e.output_values : [];
}

/** First output value (legacy single-To). */
export function primaryTo(e: KeyMapEntry): string {
  return outputValuesEff(e)[0] ?? "";
}

export type { ApplyKeyMapOutputBinding } from "../models/pipeline";

/** Apply output bindings (ADR-0037) — canonical bindings only. */
export function applyKeymapOutputBindings(args: {
  output_bindings?: ApplyKeyMapOutputBinding[];
  factCols: string[];
  mapColumnHint?: string;
}): ApplyKeyMapOutputBinding[] {
  if (args.output_bindings?.length) return args.output_bindings;
  const dest = args.factCols[0] || "";
  if (!dest) return [];
  const mapCol = (args.mapColumnHint ?? "to").trim() || "to";
  return [{ map_column: mapCol, destination_column: dest }];
}

/**
 * Default destinations for the multi-output Apply review (ADR-0037):
 * first output → current left ON / fact column, others → map column name.
 */
export function defaultReviewDestinations(
  outCols: string[],
  currentLeftOn: string,
): string[] {
  return outCols.map((c, i) => (i === 0 && currentLeftOn.trim() ? currentLeftOn : c));
}

/**
 * Default right Join column per destination: `rightOnCols[i]`, else a
 * right column with the same name as the destination, else the destination.
 */
export function defaultReviewRightCols(
  destinations: string[],
  rightOnCols: string[],
): string[] {
  return destinations.map(
    (d, i) =>
      rightOnCols[i] ??
      rightOnCols.find((r) => r.toLowerCase() === d.toLowerCase()) ??
      d,
  );
}

/** `a, b = x, y` style ON preview text. */
export function formatJoinOn(left: string[], right: string[]): string {
  return `${left.join(", ")} = ${right.join(", ")}`;
}

/** One map output row in the Apply+Join review. */
export type ApplyReviewOutputRow = {
  mapColumn: string;
  destination: string;
  /** Include in ApplyKeyMap output_bindings. */
  includeApply: boolean;
  /** Include destination = rightCol in the rewritten Join ON. */
  includeJoin: boolean;
  rightCol: string;
};

/** Existing Join equality the user may keep when rewriting ON. */
export type ApplyReviewKeepEquality = {
  left: string;
  right: string;
  keep: boolean;
};

export type ApplyReviewState = {
  side: ApplySide;
  outputs: ApplyReviewOutputRow[];
  keepEqualities: ApplyReviewKeepEquality[];
  rewriteJoin: boolean;
};

/** Build the initial review state for a multi-output Apply. */
export function buildApplyReviewState(args: {
  side: ApplySide;
  outCols: string[];
  leftOnCols: string[];
  rightOnCols: string[];
  outputBindingsLeft?: ApplyKeyMapOutputBinding[];
  outputBindingsRight?: ApplyKeyMapOutputBinding[];
}): ApplyReviewState {
  // Anchor destination for the first output on the side being Applied.
  // `both` confirms one destination set for both sides (same bindings) —
  // default from the host (left) ON; user can edit before confirm.
  const anchorCol =
    args.side === "right"
      ? args.rightOnCols[0] ?? ""
      : args.leftOnCols[0] ?? "";
  const contextualBindings = args.side === "right" ? args.outputBindingsRight : args.outputBindingsLeft;
  const defaults = defaultReviewDestinations(args.outCols, anchorCol);
  const dests = args.outCols.map((col, i) => contextualBindings?.find((b) => b.map_column === col)?.destination_column ?? defaults[i]!);
  const defaultRights = defaultReviewRightCols(dests, args.rightOnCols);
  const rights = args.outCols.map((col, i) => args.outputBindingsRight?.find((b) => b.map_column === col)?.destination_column ?? defaultRights[i]!);
  // Default Join participation: one equality per current ON slot (extra
  // outputs like category_id stay Apply-only). Existing ON is opt-in keep
  // so rewritten keys are not duplicated beside new destinations.
  const joinSlots = Math.max(1, Math.min(args.outCols.length, args.leftOnCols.length || 1));
  return {
    side: args.side,
    outputs: args.outCols.map((mapColumn, i) => ({
      mapColumn,
      destination: dests[i]!,
      includeApply: true,
      includeJoin: i < joinSlots,
      rightCol: rights[i]!,
    })),
    keepEqualities: args.leftOnCols.map((left, i) => ({
      left,
      right: args.rightOnCols[i] ?? args.rightOnCols[0] ?? left,
      keep: false,
    })),
    rewriteJoin: false,
  };
}

/** Route confirmed bindings to the Apply side the user chose. */
export function applyReviewBindingsForSide(
  side: ApplySide,
  bindings: ApplyKeyMapOutputBinding[],
): {
  outputBindingsLeft?: ApplyKeyMapOutputBinding[];
  outputBindingsRight?: ApplyKeyMapOutputBinding[];
} {
  if (side === "left") return { outputBindingsLeft: bindings };
  if (side === "right") return { outputBindingsRight: bindings };
  return {
    outputBindingsLeft: bindings,
    outputBindingsRight: bindings,
  };
}

/** Collect Apply bindings + optional Join rewrite from review state. */
export function confirmApplyReview(state: ApplyReviewState): {
  bindings: ApplyKeyMapOutputBinding[];
  joinRewrite?: { leftOn: string[]; rightOn: string[] };
  error: string | null;
} {
  const included = state.outputs.filter((o) => o.includeApply);
  if (!included.length) {
    return { bindings: [], error: "Select at least one output to Apply." };
  }
  const seen = new Set<string>();
  for (const o of included) {
    const k = o.destination.trim().toLowerCase();
    if (!k) {
      return {
        bindings: [],
        error: "Every included output needs a destination column.",
      };
    }
    if (seen.has(k)) {
      return {
        bindings: [],
        error: `Duplicate destination column "${o.destination.trim()}".`,
      };
    }
    seen.add(k);
  }
  const bindings = included.map((o) => ({
    map_column: o.mapColumn,
    destination_column: o.destination.trim(),
  }));

  if (!state.rewriteJoin || state.side === "right") {
    return { bindings, error: null };
  }

  const leftOn: string[] = [];
  const rightOn: string[] = [];
  for (const eq of state.keepEqualities) {
    if (!eq.keep) continue;
    if (!eq.left.trim() || !eq.right.trim()) {
      return {
        bindings: [],
        error: "Kept Join equalities need both left and right columns.",
      };
    }
    leftOn.push(eq.left.trim());
    rightOn.push(eq.right.trim());
  }
  for (const o of state.outputs) {
    if (!o.includeJoin) continue;
    if (!o.includeApply) {
      return {
        bindings: [],
        error: `Join uses "${o.mapColumn}" — include it in Apply too.`,
      };
    }
    if (!o.rightCol.trim()) {
      return {
        bindings: [],
        error: "Every Join equality needs a right column.",
      };
    }
    leftOn.push(o.destination.trim());
    rightOn.push(o.rightCol.trim());
  }
  if (!leftOn.length) {
    return {
      bindings: [],
      error: "Join rewrite needs at least one equality (keep old or map output).",
    };
  }
  return {
    bindings,
    joinRewrite: { leftOn, rightOn },
    error: null,
  };
}

/** @deprecated Prefer confirmApplyReview — kept for older unit checks. */
export function validateApplyReview(
  destinations: string[],
  rights: string[],
  rewriteJoin: boolean,
): string | null {
  const state: ApplyReviewState = {
    side: "left",
    outputs: destinations.map((destination, i) => ({
      mapColumn: `out_${i}`,
      destination,
      includeApply: true,
      includeJoin: rewriteJoin,
      rightCol: rights[i] ?? "",
    })),
    keepEqualities: [],
    rewriteJoin,
  };
  return confirmApplyReview(state).error;
}

/** Stable key for dirty-buffer / uniqueness (JSON tuple). */
export function tupleKey(parts: string[]): string {
  return JSON.stringify(parts.map((p) => p.trim()));
}

export function emptyKeyMap(name = "Key map"): KeyMapDef {
  const id = `map_${slugify(name)}_${Date.now().toString(36)}`;
  const skeleton: KeyMapDef = {
    id: "",
    name: "",
    entries: [...DEFAULT_KEY_MAP_SKELETON.entries],
    storage: { ...DEFAULT_KEY_MAP_SKELETON.storage },
    from_columns: [...DEFAULT_KEY_MAP_SKELETON.from_columns],
    output_columns: [...DEFAULT_KEY_MAP_SKELETON.output_columns],
  };
  return {
    ...skeleton,
    id,
    name,
  };
}

/**
 * dbt seed / ref name for a KeyMap id — must match Rust `key_map_seed_name`
 * (`sanitize_id` then `map_` prefix). Not a second identity model.
 */
export function keyMapSeedName(mapId: string): string {
  let s = "";
  for (const c of mapId) {
    s += /[a-zA-Z0-9_]/.test(c) ? c : "_";
  }
  if (!s) s = "q";
  else if (/^[0-9]/.test(s)) s = `q_${s}`;
  return s.startsWith("map_") ? s : `map_${s}`;
}

export type ValidateKeyMapOpts = {
  /** ADR-0028: duplicate From allowed when ranges do not overlap. */
  timeMode?: "none" | "range_scd";
  validFromColumn?: string;
  validToColumn?: string;
  /** ADR-0037: required length of output_values (default 1). */
  outputArity?: number;
};

export { parseScdBound, parseScdBoundDetailed } from "./scdBound";
import { parseScdBound } from "./scdBound";

/**
 * Draft-editor soft validation (trim / empty / duplicate / range-SCD overlap).
 * Not authoritative for warehouse writes — Host `KeyMapDef::validate` + SCD
 * overlap under advisory lock refuse invalid Source mutations. Keep for
 * keystroke UX only; do not treat as a Save gate (Phase 1a).
 *
 * Removal conditions (all required):
 * 1. Editor Save / Confirm always goes through Host `write_key_map` (or a typed
 *    validate RPC) and surfaces Rust refusal text for the same cases.
 * 2. Keystroke UX either calls that Host path (debounced) or accepts presenting
 *    only structural draft hints (empty cells) without duplicate/overlap logic.
 * 3. Parity tests for overlap / duplicate From / SCD bounds are owned in Rust
 *    (`KeyMapDef::validate`, `refuse_scd_resulting_state`) and no longer assert
 *    against this function as SoT.
 */
export function validateKeyMapEntries(
  entries: KeyMapEntry[],
  arity = 1,
  opts?: ValidateKeyMapOpts,
): { ok: true; entries: KeyMapEntry[] } | { ok: false; error: string } {
  const n = Math.max(1, arity);
  const outN = Math.max(1, opts?.outputArity ?? 1);
  const range = opts?.timeMode === "range_scd";
  const vfCol = opts?.validFromColumn?.trim() || "valid_from";
  const vtCol = opts?.validToColumn?.trim() || "valid_to";
  const cleaned: KeyMapEntry[] = [];
  const seen = new Set<string>();
  const ranges = new Map<string, { from: number; to: number | null }[]>();
  for (const e of entries) {
    let parts = fromPartsEff(e).map((p) => p.trim());
    if (parts.length === 1 && n > 1) {
      while (parts.length < n) parts.push("");
    }
    if (parts.length !== n && parts.every(Boolean)) {
      return {
        ok: false,
        error: `From parts length ${parts.length} ≠ arity ${n}`,
      };
    }
    // While editing mid-flight, allow incomplete arity (pad) but reject empties once filled.
    if (parts.length < n) {
      while (parts.length < n) parts.push("");
    }
    if (parts.length > n) parts = parts.slice(0, n);
    if (parts.some((p) => !p)) {
      return { ok: false, error: "Empty From part is not allowed" };
    }
    let outs = outputValuesEff(e);
    if (outs.length < outN) {
      while (outs.length < outN) outs.push("");
    }
    if (outs.length > outN) outs = outs.slice(0, outN);
    if (outs.some((v) => !v)) {
      return {
        ok: false,
        error: `Empty output for From ${JSON.stringify(parts)}`,
      };
    }
    const key = tupleKey(parts);
    if (range) {
      const vfRaw = (e.attrs?.[vfCol] ?? "").trim();
      if (!vfRaw) {
        return {
          ok: false,
          error: `Range SCD requires ${vfCol} for From ${JSON.stringify(parts)}`,
        };
      }
      const vf = parseScdBound(vfRaw);
      if (vf == null) {
        return {
          ok: false,
          error: `Invalid ${vfCol} '${vfRaw}' (YYYY-MM-DD or HH:MM:SS; no fractional seconds)`,
        };
      }
      const vtRaw = (e.attrs?.[vtCol] ?? "").trim();
      let vt: number | null = null;
      if (vtRaw) {
        vt = parseScdBound(vtRaw);
        if (vt == null) {
          return {
            ok: false,
            error: `Invalid ${vtCol} '${vtRaw}' (YYYY-MM-DD or HH:MM:SS; no fractional seconds)`,
          };
        }
        if (vt <= vf) {
          return {
            ok: false,
            error: `${vtCol} must be > ${vfCol} for From ${JSON.stringify(parts)}`,
          };
        }
      }
      const list = ranges.get(key) ?? [];
      for (const other of list) {
        // Half-open [from,to): overlap if intervals intersect
        const aEnd = other.to ?? Number.POSITIVE_INFINITY;
        const bEnd = vt ?? Number.POSITIVE_INFINITY;
        if (other.from < bEnd && vf < aEnd) {
          return {
            ok: false,
            error: `Overlapping ranges for From ${JSON.stringify(parts)}`,
          };
        }
      }
      list.push({ from: vf, to: vt });
      ranges.set(key, list);
    } else if (seen.has(key)) {
      return {
        ok: false,
        error: `Duplicate From ${JSON.stringify(parts)}`,
      };
    }
    seen.add(key);
    // Preserve editor-only row id across validate (not part of warehouse schema).
    const rowId =
      (e as { __dwhRowId?: string; __dwhLocalId?: string }).__dwhRowId ??
      (e as { __dwhLocalId?: string }).__dwhLocalId;
    cleaned.push({
      from: parts[0]!,
      from_parts: parts,
      to: outs[0]!,
      output_values: outs,
      ...(e.attrs && Object.keys(e.attrs).length ? { attrs: e.attrs } : {}),
      ...(rowId ? { __dwhRowId: rowId } : {}),
    } as KeyMapEntry);
  }
  return { ok: true, entries: cleaned };
}

export function parseFromToPaste(
  text: string,
  arity = 1,
  outputArity = 1,
): KeyMapEntry[] {
  const n = Math.max(1, arity);
  const outN = Math.max(1, outputArity);
  const lines = text
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter(Boolean);
  const out: KeyMapEntry[] = [];
  for (const line of lines) {
    if (/^from\b/i.test(line) && /\bto\b/i.test(line)) continue;
    const parts = line.includes("\t")
      ? line.split("\t")
      : line.includes(",")
        ? line.split(",")
        : line.split(/\s+/);
    if (parts.length < n + 1) continue;
    const fromParts = parts
      .slice(0, n)
      .map((p) => p.trim().replace(/^"|"$/g, ""));
    const clean = (p: string) => p.trim().replace(/^"|"$/g, "");
    // Last output absorbs extra delimiters (legacy single-To behavior at outN=1).
    const tail = parts.slice(n);
    const outputs =
      outN === 1
        ? [
            tail
              .join(line.includes(",") ? "," : "\t")
              .trim()
              .replace(/^"|"$/g, ""),
          ]
        : Array.from({ length: outN }, (_, i) =>
            i < outN - 1
              ? clean(tail[i] ?? "")
              : clean(
                  tail
                    .slice(i)
                    .join(line.includes(",") ? "," : "\t"),
                ),
          );
    if (fromParts.every(Boolean)) {
      out.push({
        from_parts: fromParts,
        output_values: outputs,
      });
    }
  }
  return out;
}

function upsertNormalizeBeforeJoin(
  steps: TransformationStep[],
  joinIndex: number,
  columns: string[],
  ops: NormalizeOp[],
): TransformationStep[] {
  const next = [...steps];
  const existing = next.findIndex(
    (s, i) =>
      i < joinIndex &&
      s.type === "NormalizeKey" &&
      s.payload.columns.join("\0") === columns.join("\0"),
  );
  const step: TransformationStep = {
    type: "NormalizeKey",
    payload: { columns, ops },
  };
  if (existing >= 0) {
    next[existing] = step;
    return next;
  }
  next.splice(joinIndex, 0, step);
  return next;
}

export function applyNormalizeToWorkspace(
  workspace: Workspace,
  hostQueryId: string,
  joinStepIndex: number,
  rightQueryId: string,
  side: ApplySide,
  leftOn: string[],
  rightOn: string[],
  ops: NormalizeOp[],
): Workspace {
  const queries = workspace.queries.map((q) => {
    if (side !== "right" && q.id === hostQueryId) {
      return {
        ...q,
        steps: upsertNormalizeBeforeJoin(q.steps, joinStepIndex, leftOn, ops),
      };
    }
    if (side !== "left" && q.id === rightQueryId) {
      const joinLike = q.steps.length;
      return {
        ...q,
        steps: upsertNormalizeBeforeJoin(q.steps, joinLike, rightOn, ops),
      };
    }
    return q;
  });
  return { ...workspace, queries };
}

function pgDsn(c: ConnectionDef | undefined): string | null {
  const dsn = c?.postgres?.connection_string?.trim();
  return dsn || null;
}

export type KeyMapConnResolve =
  | { ok: true; dsn: string; connectionId: string }
  | { ok: false; error: string };

/**
 * Resolve Postgres DSN for a source-backed KeyMap.
 *
 * Write path (`forWrite=true`): requires an explicit `storage.connection_id`
 * with a usable DSN — never falls back to target / “any PG” (silent wrong DB).
 *
 * Read path: may fall back to a matching Explorer source’s connection only.
 * A *set* but missing/invalid `connection_id` is always an error (no silent hop).
 */
export function resolveKeyMapConnection(
  project: Project,
  map: KeyMapDef,
  connections: ConnectionDef[] = project.connections,
  forWrite = false,
): KeyMapConnResolve {
  if (map.storage?.kind !== "source") {
    return { ok: false, error: "Mapping storage is not source" };
  }
  const { source, table, connection_id } = map.storage;
  const cid = connection_id?.trim() ?? "";

  if (cid) {
    const conn = connections.find((x) => x.id === cid);
    if (!conn) {
      return {
        ok: false,
        error: `Mapping connection_id “${cid}” not found — pick a Connection in the editor (no fallback).`,
      };
    }
    const dsn = pgDsn(conn);
    if (!dsn) {
      return {
        ok: false,
        error: `Connection “${cid}” has no Postgres DSN — open Connections and save it.`,
      };
    }
    return { ok: true, dsn, connectionId: cid };
  }

  if (forWrite) {
    return {
      ok: false,
      error:
        "Mapping write requires an explicit Connection on the map (Storage → Connection). No silent fallback to target / other PG.",
    };
  }

  // Read-only convenience: Explorer source with same schema.table.
  const match = project.sources.find(
    (s: SourceDef) =>
      s.kind === "postgres" &&
      (s.schema ?? "").toLowerCase() === source.toLowerCase() &&
      (s.table_name ?? "").toLowerCase() === table.toLowerCase(),
  );
  if (match?.connection_id) {
    const conn = connections.find((x) => x.id === match.connection_id);
    const dsn = pgDsn(conn);
    if (dsn && conn) {
      return { ok: true, dsn, connectionId: conn.id };
    }
  }
  if (match?.connection_string?.trim()) {
    return {
      ok: true,
      dsn: match.connection_string.trim(),
      connectionId: match.connection_id ?? "",
    };
  }

  return {
    ok: false,
    error: `No connection for Mapping source ${source}.${table} — set Storage → Connection.`,
  };
}

/** @deprecated Prefer resolveKeyMapConnection — kept for call sites that only need DSN. */
export function resolveKeyMapConnectionString(
  project: Project,
  map: KeyMapDef,
  connections: ConnectionDef[] = project.connections,
  forWrite = false,
): string | null {
  const r = resolveKeyMapConnection(project, map, connections, forWrite);
  return r.ok ? r.dsn : null;
}

/** Accept into a draft only. Filled mappings and ambiguous proposals are untouched. */
export function mergeKeyMapProposals(
  entries: KeyMapEntry[],
  proposals: {
    from_key: string;
    to_key: string;
    ambiguous: boolean;
    from_parts?: string[];
  }[],
): KeyMapEntry[] {
  const merged = new Map(
    entries.map((entry) => [tupleKey(fromPartsEff(entry)), entry] as const),
  );
  for (const proposal of proposals) {
    if (proposal.ambiguous) continue;
    const parts =
      proposal.from_parts?.length
        ? proposal.from_parts
        : proposal.from_key.trim()
          ? [proposal.from_key]
          : [];
    if (!parts.length) continue;
    const key = tupleKey(parts);
    const cur = merged.get(key);
    if (cur && outputValuesEff(cur).some((v) => v.trim())) continue;
    merged.set(key, {
      from_parts: parts,
      output_values: [proposal.to_key],
    });
  }
  return [...merged.values()];
}

/** One named output cell from a lens / query result (ADR-0037). */
export type LensOutputCell = { column: string; value: string };

/**
 * Merge named cells into `output_values` by column name. Unnamed columns are
 * unchanged; a filled cell that differs is reported and never overwritten.
 */
export function mergeLensOutputCells(
  entry: KeyMapEntry,
  outputColumns: string[],
  cells: LensOutputCell[],
):
  | { ok: true; entry: KeyMapEntry }
  | { ok: false; error: string; conflicts: LensOutputCell[] } {
  const cols = outputColumns.length ? outputColumns : ["to"];
  const index = new Map(cols.map((c, i) => [c.trim().toLowerCase(), i] as const));
  const outs = outputValuesEff(entry).slice(0, cols.length);
  while (outs.length < cols.length) outs.push("");
  const conflicts: LensOutputCell[] = [];
  for (const cell of cells) {
    const i = index.get(cell.column.trim().toLowerCase());
    if (i === undefined) {
      return {
        ok: false,
        error: `Unknown output column “${cell.column}”`,
        conflicts: [],
      };
    }
    const cur = outs[i] ?? "";
    if (cur.trim() && cur !== cell.value) {
      conflicts.push(cell);
      continue;
    }
    if (!cur.trim()) outs[i] = cell.value;
  }
  if (conflicts.length) {
    return {
      ok: false,
      error: `Output conflict on ${conflicts.map((c) => `“${c.column}”`).join(", ")}`,
      conflicts,
    };
  }
  return {
    ok: true,
    entry: { ...entry, output_values: outs },
  };
}

/** Exact document-row identity for local revision/dirty acknowledgement, not warehouse freshness. */
export function keyMapEntrySnapshotKey(entry: KeyMapEntry): string {
  return JSON.stringify({
    from_parts: fromPartsEff(entry),
    output_values: outputValuesEff(entry),
    attrs: Object.fromEntries(Object.entries(entry.attrs ?? {}).sort(([a], [b]) => a < b ? -1 : a > b ? 1 : 0)),
  });
}
