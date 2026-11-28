/**
 * Canonical KeyMap accessors (ADR-0057).
 * Run: npx tsx src/mappings/keyMap.eff.test.ts
 */
import { fromColumnsEff, outputColumnsEff, fromPartsEff, outputValuesEff } from "./keyMap";
import type { KeyMapDef, KeyMapEntry } from "../models/pipeline";

function assert(cond: unknown, msg: string): asserts cond {
  if (!cond) throw new Error(msg);
}

function base(partial: Partial<KeyMapDef>): KeyMapDef {
  return {
    id: "km",
    name: "km",
    storage: { kind: "seed" },
    from_columns: ["from"],
    output_columns: ["to"],
    entries: [],
    ...partial,
  } as KeyMapDef;
}

{
  const from = fromColumnsEff(base({ from_columns: ["a", "b"] }));
  assert(from.join(",") === "a,b", "from_columns");
  const outs = outputColumnsEff(base({ output_columns: ["sku", "variant"] }));
  assert(outs.join(",") === "sku,variant", "output_columns");
}

{
  const e = {
    from_parts: ["x"],
    output_values: ["y"],
  } as KeyMapEntry;
  assert(fromPartsEff(e).join() === "x", "from_parts");
  assert(outputValuesEff(e).join() === "y", "output_values");
}

console.log("keyMap.eff.test.ts: ok");
