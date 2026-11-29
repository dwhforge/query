import type { MatchingMergeItem } from "@dwhforge/contracts";
import type { KeyMapDef, Workspace } from "../../models/pipeline";
import { emptyKeyMap, findApplyKeyMapIdForJoin, fromColumnsEff, fromPartsEff, outputColumnsEff, outputValuesEff, validateKeyMapEntries } from "../keyMap";
import { confirmTupleMapping, type LensTupleMapping } from "../../lib/joinLensConfirm";
import { tupleIdentity } from "../../lib/joinLensTuple";
import type { KeyMapJoinCtx } from "./types";
import { resolveJoinStepFromCtx } from "./service";

/** Read-only selection shared by batch preparation and the workbench baseline. */
export function resolveTupleMapping(workspace: Workspace, ctx: Pick<KeyMapJoinCtx, "hostQueryId" | "joinStepIndex" | "rightQueryId" | "leftOn" | "rightOn" | "probeSide">, strictAttached = true):
  { map: KeyMapDef | undefined; name: string; fromColumns: string[]; outputColumns: string[] } | { error: string } {
  const fromColumns = ctx.leftOn.map((column, i) => `from_${i + 1}_${column}`);
  const outputColumns = ctx.rightOn.map((column, i) => `to_${i + 1}_${column}`);
  const name = `Join aliases ${ctx.hostQueryId} (${ctx.leftOn.join(", ")}) → ${ctx.rightQueryId} (${ctx.rightOn.join(", ")})`;
  const maps = workspace.key_maps ?? [];
  const preferredId = findApplyKeyMapIdForJoin(workspace, ctx);
  const compatible = (map: KeyMapDef) => (map.storage?.kind ?? "seed") === "seed"
    && (map.time_mode ?? "none") === "none"
    && tupleIdentity(fromColumnsEff(map)) === tupleIdentity(fromColumns)
    && tupleIdentity(outputColumnsEff(map)) === tupleIdentity(outputColumns);
  const preferred = maps.find(m => m.id === preferredId);
  if (strictAttached && preferredId && (!preferred || !compatible(preferred))) return {
    error: "The Join already uses an incompatible Mapping. Review it before applying full tuples; no Mapping was changed.",
  };
  return { map: preferred && compatible(preferred) ? preferred : maps.find(m => m.name === name && compatible(m)), name, fromColumns, outputColumns };
}

/** Pure, all-or-nothing batch preparation. Resolve the map and index its rows
 * once, then prepare one private result; do not replay the single-row operation. */
export function planBatchTupleMapping(workspace: Workspace, ctx: KeyMapJoinCtx, selections: LensTupleMapping[],
  authorized?: readonly MatchingMergeItem[]):
  { map: KeyMapDef; joinCtx: KeyMapJoinCtx } | { error: string } {
  return prepareTuples(workspace, ctx, selections, true, authorized);
}

/** Suggest Right retains its single-row behavior and never authorizes replacement. */
export function planTupleMapping(workspace: Workspace, ctx: KeyMapJoinCtx, selection: LensTupleMapping):
  { map: KeyMapDef; joinCtx: KeyMapJoinCtx } | { error: string } {
  return prepareTuples(workspace, ctx, [selection], false);
}

function prepareTuples(workspace: Workspace, ctx: KeyMapJoinCtx, selections: LensTupleMapping[], batch: boolean,
  authorized?: readonly MatchingMergeItem[]):
  { map: KeyMapDef; joinCtx: KeyMapJoinCtx } | { error: string } {
  if (!selections.length) return { error: "Select at least one complete tuple before applying a batch." };
  if (resolveJoinStepFromCtx(workspace, ctx) !== ctx.joinStepIndex) return { error: "Join changed. Reopen Suggest Right before adding a Mapping." };
  const resolved = resolveTupleMapping(workspace, ctx, batch);
  if ("error" in resolved) return resolved;
  const { map: existing, name, fromColumns, outputColumns } = resolved;
  const base = existing ?? { ...emptyKeyMap(name), from_columns: fromColumns, output_columns: outputColumns };
  const entries = [...base.entries];
  const positions = new Map<string, number>();
  const duplicates = new Set<string>();
  for (const [i, entry] of entries.entries()) {
    const key = tupleIdentity(fromPartsEff(entry));
    if (positions.has(key)) duplicates.add(key);
    positions.set(key, i);
  }
  const merge = authorized && new Map(authorized.map(item => [tupleIdentity(item.mapKey), item]));
  const seen = new Set<string>();
  const fail = (key: string, message: string) => ({ error: batch ? `Source tuple ${key}: ${message}` : message });
  for (const selection of selections) {
    const key = tupleIdentity(selection.fromParts);
    if (tupleIdentity(ctx.leftOn) !== tupleIdentity(selection.leftOn) || tupleIdentity(ctx.rightOn) !== tupleIdentity(selection.rightOn)) {
      return fail(key, "Join fields changed. Reopen Find Matches before applying a batch.");
    }
    const valid = confirmTupleMapping(selection.leftOn, selection.rightOn, selection.fromParts, selection.outputValues);
    if ("error" in valid) return fail(key, valid.error);
    if (seen.has(key) || duplicates.has(key)) return fail(key, "Mapping contains duplicate From tuples. Resolve duplicates in Mapping first.");
    seen.add(key);
    const index = positions.get(key);
    const old = index === undefined ? undefined : entries[index];
    const oldOutputs = old && outputValuesEff(old);
    if (merge) {
      // Consume Rust's exact decision, not another client-side replacement policy.
      // Refuse if the actual local document differs from the authorized merge basis.
      const item = merge.get(key);
      if (!item || !["add", "replace", "already_matches"].includes(item.outcome)
        || tupleIdentity(item.proposedOutputs ?? []) !== tupleIdentity(selection.outputValues)
        || (item.outcome === "add" ? !!old : !oldOutputs || tupleIdentity(item.liveOutputs ?? []) !== tupleIdentity(oldOutputs))) {
        return fail(key, "Mapping changed or tuple is not authorized. Review changes again.");
      }
      if (item.outcome === "already_matches" && tupleIdentity(oldOutputs ?? []) !== tupleIdentity(selection.outputValues)) {
        return fail(key, "Mapping no longer matches the authorized tuple.");
      }
    } else if (oldOutputs?.some((value, i) => value !== "" && value !== selection.outputValues[i])) {
      return fail(key, "This From tuple already has different output values. Review the existing Mapping; no values were overwritten.");
    }
    const row = { ...old, from_parts: [...selection.fromParts], output_values: [...selection.outputValues] };
    if (index === undefined) entries.push(row); else entries[index] = row;
  }
  if (batch) {
    if (duplicates.size) return { error: "Mapping contains duplicate From tuples. Resolve duplicates in Mapping first." };
    // Validate the entire ready map without publishing any trim/clean result.
    for (const entry of entries) {
      const parts = fromPartsEff(entry);
      const valid = confirmTupleMapping(ctx.leftOn, ctx.rightOn, parts, outputValuesEff(entry));
      if ("error" in valid) return { error: `Mapping source tuple ${tupleIdentity(parts)} is not ready to Apply: ${valid.error}` };
    }
    const readiness = validateKeyMapEntries(entries, fromColumns.length, { outputArity: outputColumns.length });
    if (!readiness.ok) return { error: `Mapping cannot represent this batch under the existing KeyMap validation rules: ${readiness.error}. No tuple values were normalized or written.` };
  }
  return {
    map: { ...base, entries },
    joinCtx: { ...ctx, probeSide: "left", applyLeftOn: [...ctx.leftOn], applyRightOn: [...ctx.rightOn],
      outputColumnLeft: ctx.leftOn[0], outputColumnRight: ctx.rightOn[0],
      outputBindingsLeft: outputColumns.map((map_column, i) => ({ map_column, destination_column: ctx.leftOn[i]! })),
      outputBindingsRight: outputColumns.map((map_column, i) => ({ map_column, destination_column: ctx.rightOn[i]! })),
    },
  };
}
