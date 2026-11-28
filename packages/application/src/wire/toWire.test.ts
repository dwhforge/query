/**
 * Wire conversion + typed Host args (ADR-0056 Phase 0.1).
 */
import type { KeyMapWhArgs, SaveProjectArgs } from "@dwhforge/contracts";
import { emptyProject, type KeyMapDef, type Project } from "../models/pipeline";
import {
  keyMapWhArgs,
  saveProjectArgs,
  toWireKeyMapDef,
  toWireProject,
  toWireTransformationStep,
} from "./toWire";

function assert(cond: unknown, msg: string): asserts cond {
  if (!cond) throw new Error(msg);
}

{
  const draft: Project = {
    id: "p",
    name: "Draft",
    dbt_target: "v1",
    connections: [],
    sources: [],
    workspace: {
      queries: [
        {
          id: "q1",
          name: "q1",
          // Incomplete JOIN draft — empty ON is allowed in Application drafts.
          steps: [
            {
              type: "Join",
              payload: {
                right_query_id: "q2",
                join_type: "left",
                left_on: [],
                right_on: [],
              },
            },
          ],
        },
      ],
      focus_query_id: "q1",
    },
  };
  const wire = toWireProject(draft);
  assert(wire.format_version === 5, "format_version filled");
  assert(wire.execution_engine === "duckdb", "engine default");
  assert(wire.workspace.key_maps.length === 0, "key_maps required array");
  assert(wire.root_path === null || wire.root_path === undefined, "no root");
  const args: SaveProjectArgs = saveProjectArgs("/tmp/p.json", draft);
  assert(args.project.id === "p", "SaveProjectArgs typed");
  assert(args.path === "/tmp/p.json", "path");
}

{
  const map: KeyMapDef = {
    id: "m1",
    name: "Map",
    entries: [{ from: "a", to: "b" }],
    // Draft omits storage / from_column — wire fills Rust defaults.
  };
  const wire = toWireKeyMapDef(map);
  assert(wire.storage.kind === "seed", "storage default seed");
  assert(wire.from_column === "from", "from_column default");
  const wh: KeyMapWhArgs = keyMapWhArgs({
    keyMap: map,
    connectionString: "postgres://x",
    delta: {
      upserts: [{ from: "a", to: "b" }],
      deletedFroms: [],
    },
  });
  assert(wh.keyMap.id === "m1", "KeyMapWhArgs.keyMap");
  assert(wh.delta?.upserts.length === 1, "delta upserts");
}

{
  const step = toWireTransformationStep({
    type: "LoadCsv",
    payload: { path: "data.csv" },
  });
  assert(step.type === "LoadCsv", "LoadCsv");
  assert(step.payload.path_kind === "absolute", "path_kind default");
}

{
  const full = emptyProject("Full");
  full.root_path = "/tmp/full.json";
  const wire = toWireProject(full);
  assert(wire.root_path === "/tmp/full.json", "runtime root_path kept for Host");
  assert(Array.isArray(wire.outputs), "outputs");
}

console.log("ok toWire.test.ts");
