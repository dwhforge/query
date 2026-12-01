/**
 * Canonical KeyMap accessors + seed-name parity (ADR-0057).
 * Run: npx tsx src/mappings/keyMap.eff.test.ts
 *
 * `*Eff` here are empty-default wrappers over canonical fields only — not dual-field
 * soft reads. Remove when call sites use `from_columns` / `from_parts` / etc. directly.
 */
import {
  fromColumnsEff,
  outputColumnsEff,
  fromPartsEff,
  outputValuesEff,
  keyMapSeedName,
} from "./keyMap";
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

{
  // Parity with Rust `key_map_seed_name` / `sanitize_id`.
  assert(keyMapSeedName("supplier") === "map_supplier", "prefix");
  assert(keyMapSeedName("map_supplier") === "map_supplier", "keep map_");
  assert(keyMapSeedName("12ab") === "map_q_12ab", "leading digit");
  assert(keyMapSeedName("") === "map_q", "empty");
  assert(keyMapSeedName("a-b.c") === "map_a_b_c", "non-alnum");
}

console.log("keyMap.eff.test.ts: ok");
