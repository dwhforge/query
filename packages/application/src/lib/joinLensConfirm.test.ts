import assert from "node:assert/strict";
import { confirmTupleMapping } from "./joinLensConfirm";

assert.deepEqual(
  confirmTupleMapping(["a", "b"], ["x", "y"], ["1", "2"], ["A", "B"]),
  { leftOn: ["a", "b"], rightOn: ["x", "y"], fromParts: ["1", "2"], outputValues: ["A", "B"] },
);
assert.match(
  (confirmTupleMapping(["a"], ["x"], ["1", "2"], ["A"]) as { error: string }).error,
  /aligned/,
);
assert.match(
  (confirmTupleMapping(["a", "A"], ["x", "y"], ["1", "2"], ["A", "B"]) as { error: string }).error,
  /unique left/,
);
assert.match(
  (confirmTupleMapping(["a"], ["x"], [null], ["A"]) as { error: string }).error,
  /NULL|Empty|Mapping/,
);

console.log("joinLensConfirm.test.ts: ok");
