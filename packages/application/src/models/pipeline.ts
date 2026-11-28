/**
 * Application project helpers over Rust-generated contracts (ADR-0056 Z1).
 *
 * Domain IR types are re-exported from `@dwhforge/contracts` — no parallel SoT.
 *
 * **Migration debt (ADR-0056):** helpers in this file (`targetKey`, `syncSourcesFromQueries`,
 * identity allocators, publish/route helpers, `emptyProject`) are **not** permanently
 * TypeScript-owned. Classify and migrate by vertical slice; do not add new manual
 * domain model conversions here.
 */
import {
  DEFAULT_DBT_TARGET,
  DEFAULT_DESTINATION,
  DEFAULT_EXECUTION_ENGINE,
  DEFAULT_FILE_PATH_KIND,
  DEFAULT_MATERIALIZATION,
  DEFAULT_QUERY_EXECUTION,
  DEFAULT_S3_PARAMS,
  PROJECT_FORMAT_VERSION,
  type ConnectionDef,
  type Destination,
  type DestinationKind,
  type ExecutionEngine,
  type ObjectKind,
  type ObjectTarget,
  type Project,
  type QueryDef,
  type QueryExecution,
  type S3Params,
  type SourceDef,
  type WarehouseDialect,
} from "@dwhforge/contracts";

export type {
  ApplyKeyMapOutputBinding,
  CanvasLayout,
  ConnectionBinding,
  ConnectionDef,
  ConnectionKind,
  DbtTarget,
  DeriveMode,
  DeriveOp,
  DeriveOpId,
  Destination,
  DestinationKind,
  DuckdbParams,
  ExecutionEngine,
  FilePathKind,
  JoinType,
  KeyMapAuthoringContext,
  KeyMapDef,
  KeyMapEntry,
  KeyMapStorage,
  KeyMapTimeMode,
  Materialization,
  NormalizeOp,
  ObjectKind,
  ObjectTarget,
  PostgresParams,
  Project,
  ProjectReference,
  QueryDef,
  QueryExecution,
  S3Params,
  SourceDef,
  SourceKind,
  SqlDialectTag,
  TransformationStep,
  TrimCaseMode,
  WarehouseDialect,
  Workspace,
} from "@dwhforge/contracts";

export { PROJECT_FORMAT_VERSION } from "@dwhforge/contracts";

export type { PgImportRegistry } from "./pgImport";

/** Preview column metadata — Host DTO GENERATE deferred (Z3). */
export type ColumnType = "INTEGER" | "VARCHAR" | "FLOAT" | "TIMESTAMP" | "BOOLEAN";

export interface ColumnMetadata {
  name: string;
  type: ColumnType | string;
}

export interface TableSchema {
  columns: ColumnMetadata[];
}

/** Preview result — Host DTO GENERATE deferred (Z3). */
export interface PreviewResult {
  columns: ColumnMetadata[];
  rows: unknown[][];
  sql: string;
}

/** Temporary graph/picker helpers — migration debt pending xref/graph slice (ADR-0056). */
export function isExternalTarget(
  t: ObjectTarget,
): t is { scope: "reference"; reference_id: string; kind: ObjectKind; id: string } {
  return typeof t === "object" && t !== null && "scope" in t && t.scope === "reference";
}

export function localTargetId(t: ObjectTarget): string | null {
  return typeof t === "string" ? t : null;
}

/** Temporary graph/picker key helper — pending graph/xref slice (ADR-0056). */
export function targetKey(t: ObjectTarget): string {
  if (typeof t === "string") return t;
  return `xref:${t.reference_id}:${t.kind}:${t.id}`;
}

export function externalTarget(
  referenceId: string,
  kind: ObjectKind,
  id: string,
): ObjectTarget {
  return { scope: "reference", reference_id: referenceId, kind, id };
}

/** Slug fragment from a human name / filename (stable, readable ids). */
export function slugify(name: string, maxLen = 40): string {
  const base = name
    .trim()
    .replace(/\.[a-z0-9]+$/i, "")
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, "_")
    .replace(/^_|_$/g, "")
    .slice(0, maxLen);
  return base || "item";
}

/**
 * Client-proposed local id (`prefix_slug`). Durable identity semantics are Rust-owned;
 * client-proposed ids are permitted where the domain contract supports them (X-014).
 * Temporary pending identity slice — no UUID-only RPC.
 */
export function newId(
  prefix: string,
  nameHint = "item",
  existing: Iterable<string> = [],
): string {
  const taken = new Set(existing);
  const slug = slugify(nameHint);
  let id = `${prefix}_${slug}`;
  let n = 2;
  while (taken.has(id)) {
    id = `${prefix}_${slug}_${n}`;
    n += 1;
  }
  return id;
}

export function newQueryId(nameHint = "query", existing: Iterable<string> = []): string {
  return newId("q", nameHint, existing);
}

export function newSourceId(nameHint = "source", existing: Iterable<string> = []): string {
  return newId("src", nameHint, existing);
}

export function newConnectionId(
  nameHint = "connection",
  existing: Iterable<string> = [],
): string {
  return newId("conn", nameHint, existing);
}

export function newProjectId(nameHint = "project"): string {
  return newId("proj", nameHint);
}

/** Presentation initial S3 form values from Rust `S3Params::default` fixture. */
export function emptyS3Params(): S3Params {
  const d = DEFAULT_S3_PARAMS;
  return {
    provider: d.provider,
    region: d.region ?? undefined,
    endpoint: d.endpoint ?? undefined,
    access_key_id: d.access_key_id ?? undefined,
    secret_access_key: d.secret_access_key ?? undefined,
    session_token: d.session_token ?? undefined,
    url_style: d.url_style ?? undefined,
    use_ssl: d.use_ssl,
    verify_ssl: d.verify_ssl,
  };
}

/** Optional seed from `~/.dwhforge-query/settings.json` (app defaults — user preference). */
export type ProjectDefaults = {
  default_target_dialect?: WarehouseDialect;
  default_dbt_target?: Project["dbt_target"];
  default_execution_engine?: ExecutionEngine;
  default_destination_kind?: DestinationKind;
};

/**
 * New untitled project. Uses generated Rust constants/fixtures for domain defaults;
 * overlays app settings (user preference) and client-proposed ids. Not a migration path.
 */
export function emptyProject(
  name = "Untitled",
  defaults?: ProjectDefaults,
): Project {
  const engine =
    defaults?.default_execution_engine ??
    defaults?.default_target_dialect ??
    DEFAULT_EXECUTION_ENGINE;
  const destKind = defaults?.default_destination_kind ?? engine;
  return {
    format_version: PROJECT_FORMAT_VERSION,
    id: newProjectId(name),
    name,
    project_uid: crypto.randomUUID(),
    references: [],
    connection_bindings: [],
    connections: [],
    sources: [],
    workspace: { queries: [], focus_query_id: "", key_maps: [] },
    dbt_target: defaults?.default_dbt_target ?? DEFAULT_DBT_TARGET,
    execution_engine: engine,
    destination:
      destKind === "postgres"
        ? { kind: "postgres" }
        : { ...DEFAULT_DESTINATION },
    outputs: [],
    materialization: DEFAULT_MATERIALIZATION,
    target_dialect: engine,
  };
}

export function queryExecution(q: QueryDef): QueryExecution {
  return q.execution ?? DEFAULT_QUERY_EXECUTION;
}

/** Temporary read helper — pending project-route slice. */
export function projectDialect(p: Project): WarehouseDialect {
  return p.execution_engine ?? p.target_dialect ?? DEFAULT_EXECUTION_ENGINE;
}

export function projectEngine(p: Project): ExecutionEngine {
  return p.execution_engine ?? p.target_dialect ?? DEFAULT_EXECUTION_ENGINE;
}

export function projectDestination(p: Project): Destination {
  return p.destination ?? { ...DEFAULT_DESTINATION };
}

/** Temporary publish-set helper — pending mapping/publish slice. */
export function isPublishedOutput(p: Project, queryId: string): boolean {
  const outs = p.outputs ?? [];
  if (outs.length === 0) {
    return queryId === p.workspace.focus_query_id;
  }
  return outs.includes(queryId);
}

export function togglePublishedOutput(p: Project, queryId: string): Project {
  const focus = p.workspace.focus_query_id;
  const outs = p.outputs ?? [];
  let next: string[];
  if (outs.length === 0) {
    if (queryId === focus) return p;
    next = [focus, queryId].filter(Boolean);
  } else if (outs.includes(queryId)) {
    next = outs.filter((id) => id !== queryId);
  } else {
    next = [...outs, queryId];
  }
  return { ...p, outputs: next };
}

export function routeLabel(p: Project): string {
  const eng = projectEngine(p);
  const dest = projectDestination(p).kind;
  if (eng === dest) return eng;
  return `${eng}→${dest}`;
}

export function connectionById(
  project: Project,
  id: string | undefined,
): ConnectionDef | undefined {
  if (!id) return undefined;
  return (project.connections ?? []).find((c) => c.id === id);
}

/** Last concrete path segment. Skips globs; strips a trailing `.parquet`. */
export function parquetSourceName(path: string, fallback = "parquet"): string {
  const parts = path
    .trim()
    .replace(/[\\/]+$/, "")
    .split(/[/\\]/)
    .filter(Boolean);
  for (let i = parts.length - 1; i >= 0; i--) {
    const part = parts[i];
    if (part.includes("*") || part.includes("?")) continue;
    if (part.toLowerCase().endsWith(".parquet")) {
      return part.replace(/\.parquet$/i, "") || fallback;
    }
    return part;
  }
  return fallback;
}

/**
 * Mirror Load* steps into Sources catalog (idempotent).
 * Temporary pending catalog/sync domain slice (ADR-0056).
 */
export function syncSourcesFromQueries(
  sources: SourceDef[],
  queries: QueryDef[],
): SourceDef[] {
  const next = [...sources];
  const keyOf = (s: SourceDef) =>
    s.kind === "postgres"
      ? `pg:${s.connection_id ?? s.connection_string}|${s.schema ?? "public"}.${s.table_name}`
      : `${s.kind}:${s.connection_id ?? ""}:${s.path}`;

  const seen = new Set(next.map(keyOf));
  const existingByKey = new Map(sources.map((s) => [keyOf(s), s] as const));

  for (const q of queries) {
    const step = q.steps[0];
    if (!step) continue;
    if (step.type === "LoadCsv") {
      const key = `csv::${step.payload.path}`;
      if (seen.has(key)) continue;
      seen.add(key);
      const fileName = step.payload.path.split(/[/\\]/).pop() ?? q.name;
      next.push({
        id: newSourceId(fileName, next.map((s) => s.id)),
        name: fileName,
        kind: "csv",
        path: step.payload.path,
        path_kind: step.payload.path_kind ?? DEFAULT_FILE_PATH_KIND,
        hive_partitioning: false,
      });
    } else if (step.type === "LoadParquet") {
      const key = `parquet:${step.payload.connection_id ?? ""}:${step.payload.path}`;
      if (seen.has(key)) continue;
      seen.add(key);
      const fileName = parquetSourceName(step.payload.path, q.name);
      const existing = existingByKey.get(key);
      next.push({
        id: newSourceId(fileName, next.map((s) => s.id)),
        name: fileName,
        kind: "parquet",
        path: step.payload.path,
        path_kind: step.payload.path_kind ?? DEFAULT_FILE_PATH_KIND,
        connection_id: step.payload.connection_id ?? undefined,
        hive_partitioning: existing?.hive_partitioning ?? false,
      });
    } else if (step.type === "LoadPostgres") {
      const schema = step.payload.schema || "public";
      const key = `pg:${step.payload.connection_id ?? step.payload.connection_string}|${schema}.${step.payload.table_name}`;
      if (seen.has(key)) continue;
      seen.add(key);
      const tableLabel = `${schema}.${step.payload.table_name}`;
      next.push({
        id: newSourceId(tableLabel, next.map((s) => s.id)),
        name: tableLabel,
        kind: "postgres",
        path_kind: DEFAULT_FILE_PATH_KIND,
        hive_partitioning: false,
        connection_id: step.payload.connection_id ?? undefined,
        connection_string: step.payload.connection_string || undefined,
        schema,
        table_name: step.payload.table_name,
      });
    }
  }
  return next;
}
