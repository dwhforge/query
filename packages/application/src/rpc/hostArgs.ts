/**
 * Typed Host arg packaging — identity only (ADR-0056 Z1).
 * No domain field conversion; callers pass `@dwhforge/contracts` values.
 */
import type {
  KeyMapDef,
  KeyMapDirtyDelta,
  KeyMapWhArgs,
  PgImportRegistry,
  Project,
  SaveProjectArgs,
} from "@dwhforge/contracts";

export function saveProjectArgs(path: string, project: Project): SaveProjectArgs {
  return { path, project };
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
    keyMap: input.keyMap,
    connectionString: input.connectionString,
    expectedContentHash: input.expectedContentHash ?? undefined,
    delta: input.delta ?? undefined,
    // Pass project.pg_import as-is. Never synthesize an empty registry —
    // Host treats absence as missing authorization (Phase 1a trust boundary).
    importRegistry: input.importRegistry ?? undefined,
    limit: input.limit,
    offset: input.offset,
    fromPrefix: input.fromPrefix,
    fromExact: input.fromExact,
  };
}
