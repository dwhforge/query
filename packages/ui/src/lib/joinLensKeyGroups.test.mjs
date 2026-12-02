import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import vm from "node:vm";

// No UI framework required: run the grouping implementation directly after
// erasing its TypeScript-only declarations (the logic is plain JavaScript).
const path = new URL("./joinLensKeyGroups.ts", import.meta.url);
const source = readFileSync(path, "utf8")
  .replace(/export type JoinKeyGroup = \{[\s\S]*?\};/, "")
  .replace(/export function groupJoinKeyRows\(\n  visibleIndices: readonly number\[\],\n  keyForRow: \(index: number\) => readonly unknown\[\],\n\): JoinKeyGroup\[\] \{/, "function groupJoinKeyRows(visibleIndices, keyForRow) {")
  .replace(/const groups: JoinKeyGroup\[\] = \[\];/, "const groups = [];")
  .replace(/new Map<string, JoinKeyGroup>\(\)/, "new Map()");
const groupJoinKeyRows = vm.runInNewContext(`${source}\ngroupJoinKeyRows`);
function group(rows, cols) {
  return groupJoinKeyRows(rows.map((_,i) => i), i => cols.map(c => rows[i][c]));
}
for (const arity of [1,2,3,5]) {
  const a = Array.from({length: arity}, (_,i) => `v${i}`);
  const b = [...a]; b[arity-1] = "different";
  const cols = a.map((_,i) => i);
  const result = group([a,a,b],cols);
  assert.equal(result.length,2,`arity=${arity}`);
  assert.deepEqual(Array.from(result[0].indices),[0,1]);
  assert.deepEqual(Array.from(result[1].indices),[2]);
}
// Month is not a JOIN key: source rows still remain available for the center.
assert.equal(group([["COM-NPK16","2024-06"],["COM-NPK16","2024-07"]],[0]).length,1);
assert.equal(group([["COM-NPK16","2024-06"],["COM-NPK16","2024-07"]],[0,1]).length,2);
assert.equal(group([["ab","c"],["a","bc"]],[0,1]).length,2);
assert.equal(group([[1,"UK"],["1","UK"]],[0,1]).length,2);
assert.equal(group([[null,"UK"],[null,"UK"]],[0,1]).length,2);
console.log("joinLensKeyGroups: 1/2/3/5-field tuples and sample multiplicity OK");
