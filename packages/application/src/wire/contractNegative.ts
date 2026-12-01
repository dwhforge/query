/**
 * Negative compile cases for wire contracts (ADR-0056 Phase 0.1).
 *
 * Included in `tsc --noEmit`. Each `@ts-expect-error` MUST remain an error;
 * if a case starts compiling, typecheck fails (unused @ts-expect-error).
 */
import type {
  KeyMapDef,
  KeyMapWhArgs,
  Project,
  SaveProjectArgs,
} from "@dwhforge/contracts";

// Missing required Project.workspace
export const badProjectMissingWorkspace: Project = {
  format_version: 6,
  id: "p",
  name: "x",
  connections: [],
  sources: [],
  // @ts-expect-error Project requires workspace
  workspace: undefined,
  dbt_target: "v1",
  execution_engine: "duckdb",
  destination: { kind: "duckdb" },
  outputs: [],
  materialization: "table",
  target_dialect: "duckdb",
};

// SaveProjectArgs.project must be wire Project
export const badSaveArgs: SaveProjectArgs = {
  path: "/tmp/p.json",
  // @ts-expect-error project must satisfy wire Project
  project: { id: "p", name: "x" },
};

// KeyMapDef requires storage on the wire
export const badKeyMap: KeyMapDef = {
  id: "m",
  name: "M",
  entries: [],
  // @ts-expect-error storage is required on wire KeyMapDef
  storage: undefined,
  from_columns: ["from"],
  output_columns: ["to"],
};

export const badWhArgs: KeyMapWhArgs = {
  // @ts-expect-error keyMap must be wire KeyMapDef (storage + from_columns)
  keyMap: { id: "m", name: "M", entries: [] },
  connectionString: "postgres://x",
};
