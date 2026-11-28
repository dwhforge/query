import { describe, expect, it } from "vitest";
import { fromColumnsEff, outputColumnsEff } from "./keyMap";
import type { KeyMapDef } from "../models/pipeline";

function base(partial: Partial<KeyMapDef>): KeyMapDef {
  return {
    id: "km",
    name: "km",
    storage: { kind: "seed" },
    from_column: "",
    to_column: "",
    from_columns: [],
    output_columns: [],
    entries: [],
    ...partial,
  } as KeyMapDef;
}

describe("KeyMap *Eff (draft helpers, format v6)", () => {
  it("prefers canonical from_columns", () => {
    expect(
      fromColumnsEff(
        base({ from_columns: ["a", "b"], from_column: "legacy" }),
      ),
    ).toEqual(["a", "b"]);
  });

  it("outputColumnsEff mirrors Rust stale ['to'] vs to_column (F6)", () => {
    expect(
      outputColumnsEff(
        base({ output_columns: ["to"], to_column: "product_id" }),
      ),
    ).toEqual(["product_id"]);
    expect(
      outputColumnsEff(base({ output_columns: ["to"], to_column: "to" })),
    ).toEqual(["to"]);
    expect(
      outputColumnsEff(
        base({ output_columns: ["sku", "variant"], to_column: "ignored" }),
      ),
    ).toEqual(["sku", "variant"]);
  });
});
