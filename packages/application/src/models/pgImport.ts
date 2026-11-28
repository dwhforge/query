/**
 * Postgres import types (ADR-0040 / ADR-0056 Z2).
 * Plan/scan/commit/diagnose wire shapes from `@dwhforge/contracts`.
 */
export type {
  BindingStatus,
  ConfirmedBinding,
  ImportColumn,
  ImportTimeMode,
  ImportedRelation,
  MappingDecision,
  MappingKeyDiagnosis,
  PgImportCommitArgs,
  PgImportDiagnoseArgs,
  PgImportOutcome,
  PgImportPlan,
  PgImportRegistry,
  PgImportScanArgs,
  PgImportScanHit,
  PlannedRelation,
  PlannedWorkingQuery,
  RecordedWorkingQuery,
} from "@dwhforge/contracts";

/** Alias used by UI scan lists (historical name). */
export type { PgImportScanHit as PgScanHit } from "@dwhforge/contracts";
