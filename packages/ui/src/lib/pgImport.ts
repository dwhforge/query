/**
 * ADR-0040 / ADR-0056 Z2 — PgImport wire types from generated contracts.
 * `importWriteRefusal` / `writeBackBlock` are **messaging-only** helpers (migration debt:
 * Host `source_write_import_refusal` is the write gate; UI text may differ).
 * Host must remain authoritative for write refusal — X-009).
 */
import type {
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
} from "@dwhforge/contracts";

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
};

/** Historical alias. */
export type PgScanHit = PgImportScanHit;

/** Shared Save / Apply gate messaging. Null when this map is not an imported relation. */
export function importWriteRefusal(
  registry: PgImportRegistry | null | undefined,
  mapId: string,
): string | null {
  const rel = registry?.relations.find((r) => r.keymap_id === mapId);
  if (!rel) return null;
  if (rel.binding_status === "broken") {
    return "Сломанный binding — запись в relation запрещена";
  }
  if (!rel.write_back) return "Запись в эту relation не разрешена";
  return null;
}

export function relKey(schema: string, name: string): string {
  return `${schema}.${name}`;
}

/** Display hint only. The host scan's `rule_match` is the prefix authority. */
export function literalPrefixMatch(name: string, prefixes: string[]): boolean {
  return prefixes.some((p) => p.length > 0 && name.startsWith(p));
}

/**
 * UI messaging for write-back eligibility (X-009 migration debt).
 * Host must still enforce write policy.
 */
export function writeBackBlock(
  kind: string,
  insertOk: boolean,
  updateOk: boolean,
  deleteOk: boolean,
  uniqueSets: string[][],
  binding: ConfirmedBinding,
): string | null {
  if (kind !== "table" && kind !== "partitioned_table") {
    return "Запись доступна только для таблиц";
  }
  if (!(insertOk && updateOk && deleteOk)) {
    return "Нужны права INSERT, UPDATE и DELETE";
  }
  const key = binding.from_columns.map((c) => c.toLowerCase());
  if (binding.time_mode === "range_scd" && binding.valid_from_column) {
    key.push(binding.valid_from_column.toLowerCase());
  }
  const ok = uniqueSets.some((set) => {
    const got = set.map((c) => c.toLowerCase()).sort().join("\0");
    return got === [...key].sort().join("\0");
  });
  if (!ok) return "Нет уникального ограничения на идентичность строки";
  return null;
}
