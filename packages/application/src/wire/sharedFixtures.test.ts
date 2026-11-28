/**
 * Shared wire JSON fixtures (packages/contracts/fixtures/wire-contract-phase0.1)
 * checked as TypeScript contract types + Application → wire conversion round-trip.
 */
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import type {
  KeyMapDef,
  KeyMapDirtyDelta,
  KeyMapWhArgs,
  ObjectTarget,
  PgImportRegistry,
  Project,
  SaveProjectArgs,
} from "@dwhforge/contracts";
import { emptyProject } from "../models/pipeline";
import { keyMapWhArgs, saveProjectArgs, toWireProject } from "./toWire";

function assert(cond: unknown, msg: string): asserts cond {
  if (!cond) throw new Error(msg);
}

/** Resolve repo fixtures even when the unit runner bundles into a temp dir. */
function fixtureDir(): string {
  const cwd = process.cwd();
  const candidates = [
    join(cwd, "packages/contracts/fixtures/wire-contract-phase0.1"),
    join(cwd, "contracts/fixtures/wire-contract-phase0.1"),
    join(cwd, "../contracts/fixtures/wire-contract-phase0.1"),
    join(cwd, "../../packages/contracts/fixtures/wire-contract-phase0.1"),
  ];
  const hit = candidates.find((p) => existsSync(join(p, "project_minimal.json")));
  assert(hit, `wire fixtures not found from cwd=${cwd}`);
  return hit;
}

function loadJson<T>(name: string): T {
  return JSON.parse(readFileSync(join(fixtureDir(), name), "utf8")) as T;
}

{
  const local = loadJson<ObjectTarget>("object_target_local.json");
  assert(local === "main", "local ObjectTarget");
  const ext = loadJson<ObjectTarget>("object_target_external.json");
  assert(
    typeof ext === "object" &&
      ext.scope === "reference" &&
      ext.kind === "query",
    "external ObjectTarget",
  );
}

{
  const project = loadJson<Project>("project_minimal.json");
  assert(project.workspace.focus_query_id === "main", "project workspace");
  assert(Array.isArray(project.workspace.key_maps), "key_maps");
  // Typed SaveProjectArgs construction from Application draft
  const draft = emptyProject("FromApp");
  const args: SaveProjectArgs = saveProjectArgs("/tmp/x.json", draft);
  assert(args.project.format_version === 5, "converted project");
  // Fixture project is already wire-shaped; toWireProject of a migrated empty is fine
  assert(toWireProject(draft).id.length > 0, "toWireProject");
}

{
  const map = loadJson<KeyMapDef>("keymap_def.json");
  assert(map.storage.kind === "seed", "keymap storage");
  const delta = loadJson<KeyMapDirtyDelta>("keymap_dirty_delta.json");
  assert(delta.baselines?.[0]?.fromParts[0] === "A", "delta baseline");
  const wh: KeyMapWhArgs = keyMapWhArgs({
    keyMap: {
      id: map.id,
      name: map.name,
      entries: map.entries,
      storage: map.storage,
      from_column: map.from_column,
      from_columns: map.from_columns,
      output_columns: map.output_columns,
    },
    connectionString: "postgres://fixture",
    delta: {
      upserts: delta.upserts,
      deletedFroms: delta.deletedFroms ?? [],
      deletedFromParts: delta.deletedFromParts,
      baselines: delta.baselines?.map((b) => ({
        fromParts: b.fromParts,
        existed: b.existed ?? false,
        to: b.to ?? "",
        outputs: b.outputs as Record<string, string> | undefined,
        attrs: b.attrs as Record<string, string | null> | undefined,
      })),
    },
  });
  assert(wh.keyMap.id === "map_1", "KeyMapWhArgs from fixture");
}

{
  const reg = loadJson<PgImportRegistry>("pg_import_registry.json");
  assert(reg.rule_schemas.length === 1, "rule_schemas required");
  assert(reg.relations[0]?.write_back === true, "write_back");
}

console.log("ok sharedFixtures.test.ts");
