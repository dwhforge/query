/**
 * Application draft/runtime models → Rust-generated wire contracts (ADR-0056 Phase 0.1).
 *
 * Application types stay draft-friendly (optional legacy fields, incomplete editor state).
 * Host RPC payloads use `@dwhforge/contracts` shapes. Conversions apply only serde-default
 * fillers that match Rust (`#[serde(default)]` / default fns) — not new domain rules.
 */
import type {
  ConnectionDef as WireConnectionDef,
  ImportedRelation as WireImportedRelation,
  KeyMapDef as WireKeyMapDef,
  KeyMapDirtyBaseline as WireKeyMapDirtyBaseline,
  KeyMapDirtyDelta as WireKeyMapDirtyDelta,
  KeyMapEntry as WireKeyMapEntry,
  KeyMapWhArgs,
  PgImportRegistry as WirePgImportRegistry,
  Project as WireProject,
  QueryDef as WireQueryDef,
  SaveProjectArgs,
  SourceDef as WireSourceDef,
  TransformationStep as WireTransformationStep,
  Workspace as WireWorkspace,
} from "@dwhforge/contracts";
import type {
  ConnectionDef,
  KeyMapDef,
  KeyMapEntry,
  Project,
  QueryDef,
  SourceDef,
  TransformationStep,
  Workspace,
} from "../models/pipeline";
import { migrateProject, PROJECT_FORMAT_VERSION } from "../models/pipeline";
import type { PgImportRegistry, ImportedRelation } from "../models/pgImport";
import type {
  KeyMapDirtyBaseline,
  KeyMapDirtyDelta,
} from "../mappings/dirtyDelta";

export type {
  WireProject,
  WireKeyMapDef,
  WireKeyMapEntry,
  WireKeyMapDirtyDelta,
  WirePgImportRegistry,
  SaveProjectArgs,
  KeyMapWhArgs,
};

/** Map entry shapes are wire-equivalent (attrs index type is a widen). */
export function toWireKeyMapEntry(entry: KeyMapEntry): WireKeyMapEntry {
  return {
    from: entry.from,
    from_parts: entry.from_parts,
    to: entry.to,
    output_values: entry.output_values,
    attrs: entry.attrs,
  };
}

/**
 * Draft KeyMap → wire. Fills Rust defaults for `storage` (seed) and `from_column` ("from").
 * Incomplete draft maps remain representable; Host validates durable writes.
 */
export function toWireKeyMapDef(map: KeyMapDef): WireKeyMapDef {
  return {
    id: map.id,
    name: map.name,
    entries: map.entries.map(toWireKeyMapEntry),
    storage: map.storage ?? { kind: "seed" },
    from_column: map.from_column ?? "from",
    from_columns: map.from_columns,
    to_column: map.to_column,
    output_columns: map.output_columns,
    editable_columns: map.editable_columns,
    time_mode: map.time_mode,
    valid_from_column: map.valid_from_column,
    valid_to_column: map.valid_to_column,
    authoring_context: map.authoring_context,
  };
}

export function toWireKeyMapDirtyBaseline(
  b: KeyMapDirtyBaseline,
): WireKeyMapDirtyBaseline {
  return {
    fromParts: b.fromParts,
    existed: b.existed,
    to: b.to,
    outputs: b.outputs,
    attrs: b.attrs,
  };
}

export function toWireKeyMapDirtyDelta(
  delta: KeyMapDirtyDelta,
): WireKeyMapDirtyDelta {
  return {
    upserts: delta.upserts.map(toWireKeyMapEntry),
    deletedFroms: delta.deletedFroms,
    deletedFromParts: delta.deletedFromParts,
    baselines: delta.baselines?.map(toWireKeyMapDirtyBaseline),
  };
}

export function toWireImportedRelation(
  rel: ImportedRelation,
): WireImportedRelation {
  return {
    id: rel.id,
    connection_id: rel.connection_id,
    schema: rel.schema,
    name: rel.name,
    kind: rel.kind,
    catalog_oid: rel.catalog_oid ?? undefined,
    schema_fingerprint: rel.schema_fingerprint,
    source_id: rel.source_id,
    query_id: rel.query_id,
    keymap_id: rel.keymap_id ?? undefined,
    mapping_decision: rel.mapping_decision,
    binding_status: rel.binding_status,
    binding_issues: rel.binding_issues,
    quality_notes: rel.quality_notes,
    write_back: rel.write_back ?? false,
    view_definition: rel.view_definition ?? undefined,
    view_definition_available: rel.view_definition_available ?? undefined,
  };
}

export function toWirePgImportRegistry(
  reg: PgImportRegistry,
): WirePgImportRegistry {
  return {
    prefixes: reg.prefixes,
    rule_schemas: reg.rule_schemas ?? [],
    relations: reg.relations.map(toWireImportedRelation),
    working_queries: reg.working_queries,
    applied_tokens: reg.applied_tokens,
  };
}

export function toWireConnectionDef(c: ConnectionDef): WireConnectionDef {
  return {
    id: c.id,
    name: c.name,
    kind: c.kind,
    postgres: c.postgres,
    s3: c.s3
      ? {
          provider: c.s3.provider,
          region: c.s3.region,
          endpoint: c.s3.endpoint,
          access_key_id: c.s3.access_key_id,
          secret_access_key: c.s3.secret_access_key,
          session_token: c.s3.session_token,
          url_style: c.s3.url_style,
          use_ssl: c.s3.use_ssl,
          verify_ssl: c.s3.verify_ssl,
        }
      : undefined,
    duckdb: c.duckdb
      ? {
          path: c.duckdb.path,
          read_only: c.duckdb.read_only ?? true,
        }
      : undefined,
  };
}

export function toWireSourceDef(s: SourceDef): WireSourceDef {
  return {
    id: s.id,
    name: s.name,
    kind: s.kind,
    path: s.path,
    path_kind: s.path_kind ?? "absolute",
    connection_id: s.connection_id,
    connection_string: s.connection_string,
    schema: s.schema,
    table_name: s.table_name,
    hive_partitioning: s.hive_partitioning ?? false,
  };
}

export function toWireTransformationStep(
  step: TransformationStep,
): WireTransformationStep {
  switch (step.type) {
    case "LoadCsv":
      return {
        type: "LoadCsv",
        payload: {
          path: step.payload.path,
          path_kind: step.payload.path_kind ?? "absolute",
        },
      };
    case "LoadParquet":
      return {
        type: "LoadParquet",
        payload: {
          path: step.payload.path,
          path_kind: step.payload.path_kind ?? "absolute",
          connection_id: step.payload.connection_id ?? null,
        },
      };
    case "LoadPostgres":
      return {
        type: "LoadPostgres",
        payload: {
          connection_id: step.payload.connection_id ?? null,
          connection_string: step.payload.connection_string ?? "",
          schema: step.payload.schema,
          table_name: step.payload.table_name,
        },
      };
    case "LoadDuckdb":
      return {
        type: "LoadDuckdb",
        payload: {
          connection_id: step.payload.connection_id ?? null,
          path: step.payload.path ?? "",
          path_kind: step.payload.path_kind ?? "absolute",
          schema: step.payload.schema,
          table_name: step.payload.table_name,
        },
      };
    case "DeriveColumn":
      return {
        type: "DeriveColumn",
        payload: {
          name: step.payload.name,
          expression: step.payload.expression ?? "",
          mode: step.payload.mode ?? "sql",
          op: step.payload.op,
          sql_dialect: step.payload.sql_dialect,
        },
      };
    case "ApplyKeyMap":
      return {
        type: "ApplyKeyMap",
        payload: {
          column: step.payload.column ?? "",
          columns: step.payload.columns,
          output_column: step.payload.output_column,
          output_bindings: step.payload.output_bindings,
          as_of_column: step.payload.as_of_column,
          map_id: step.payload.map_id,
          entries: (step.payload.entries ?? []).map(toWireKeyMapEntry),
        },
      };
    case "FromQuery":
    case "SqlModel":
    case "Filter":
    case "SelectColumns":
    case "RenameColumn":
    case "GroupBy":
    case "SortBy":
    case "Limit":
    case "Join":
    case "Append":
    case "CustomSql":
    case "NormalizeKey":
      return step as WireTransformationStep;
    default: {
      const _exhaustive: never = step;
      return _exhaustive;
    }
  }
}

function toWireQueryDef(q: QueryDef): WireQueryDef {
  return {
    id: q.id,
    name: q.name,
    steps: q.steps.map(toWireTransformationStep),
    execution: q.execution ?? "local",
  };
}

export function toWireWorkspace(workspace: Workspace): WireWorkspace {
  return {
    queries: workspace.queries.map(toWireQueryDef),
    focus_query_id: workspace.focus_query_id,
    key_maps: (workspace.key_maps ?? []).map(toWireKeyMapDef),
  };
}

/**
 * Draft/runtime Project → wire Project for Host persistence/preview.
 * Uses migrateProject for legacy engine/destination fills (existing Application helper).
 */
export function toWireProject(project: Project): WireProject {
  const m = migrateProject(project);
  return {
    format_version: m.format_version ?? PROJECT_FORMAT_VERSION,
    id: m.id,
    name: m.name,
    project_uid: m.project_uid,
    references: m.references,
    connection_bindings: m.connection_bindings,
    root_path: m.root_path ?? null,
    connections: m.connections.map(toWireConnectionDef),
    sources: m.sources.map(toWireSourceDef),
    workspace: toWireWorkspace(m.workspace),
    dbt_target: m.dbt_target,
    execution_engine: m.execution_engine ?? "duckdb",
    destination: m.destination ?? {
      kind: "duckdb",
      duckdb_path: "local.duckdb",
    },
    outputs: m.outputs ?? [],
    materialization: m.materialization ?? "table",
    target_dialect: m.target_dialect ?? m.execution_engine ?? "duckdb",
    target_connection_id: m.target_connection_id,
    last_dbt_export_path: m.last_dbt_export_path ?? null,
    canvas: m.canvas
      ? { positions: m.canvas.positions }
      : null,
    mapping_checks: m.mapping_checks,
    mapping_check_runs: m.mapping_check_runs,
    pg_import: m.pg_import
      ? toWirePgImportRegistry(m.pg_import)
      : undefined,
  };
}

/** Typed Host args builders — request construction is checked against contracts. */
export function saveProjectArgs(
  path: string,
  project: Project,
): SaveProjectArgs {
  return { path, project: toWireProject(project) };
}

export function keyMapWhArgs(input: {
  keyMap: KeyMapDef;
  connectionString: string;
  expectedContentHash?: string | null;
  delta?: KeyMapDirtyDelta | null;
  importRegistry?: PgImportRegistry | null;
  limit?: number;
  offset?: number;
  fromPrefix?: string;
  fromExact?: string[][];
}): KeyMapWhArgs {
  return {
    keyMap: toWireKeyMapDef(input.keyMap),
    connectionString: input.connectionString,
    expectedContentHash: input.expectedContentHash ?? undefined,
    delta: input.delta ? toWireKeyMapDirtyDelta(input.delta) : undefined,
    importRegistry: input.importRegistry
      ? toWirePgImportRegistry(input.importRegistry)
      : undefined,
    limit: input.limit,
    offset: input.offset,
    fromPrefix: input.fromPrefix,
    fromExact: input.fromExact,
  };
}
