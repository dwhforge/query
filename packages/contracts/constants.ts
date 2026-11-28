/* eslint-disable */
/**
 * Generated from Rust via `scripts/export-ts-types.sh` (ADR-0056 Z1).
 * Rust-owned constants and Serde default fixtures — do not edit or hand-mirror.
 */
export const PROJECT_FORMAT_VERSION = 5 as const;
export const DEFAULT_FROM_COLUMN = "from" as const;
export const DEFAULT_FILE_PATH_KIND = "absolute" as const;
export const DEFAULT_EXECUTION_ENGINE = "duckdb" as const;
export const DEFAULT_QUERY_EXECUTION = "local" as const;
export const DEFAULT_MATERIALIZATION = "table" as const;
export const DEFAULT_DBT_TARGET = "v1" as const;
export const DEFAULT_DERIVE_MODE = "sql" as const;
export const DEFAULT_KEY_MAP_STORAGE = {"kind":"seed"} as const;
export const DEFAULT_DESTINATION = {"kind":"duckdb","duckdb_path":"local.duckdb"} as const;
export const DEFAULT_S3_PARAMS = {"provider":"config","region":"us-east-1","endpoint":null,"access_key_id":null,"secret_access_key":null,"session_token":null,"url_style":"path","use_ssl":true,"verify_ssl":true} as const;
/** Rust `KeyMapDef::new("", "")` skeleton (empty id/name — overlay before use). */
export const DEFAULT_KEY_MAP_SKELETON = {"id":"","name":"","entries":[],"storage":{"kind":"seed"},"from_column":"from","to_column":"to","output_columns":["to"]} as const;

/** ADR-0044 Matching run caps — SoT in dwh-engine matching/caps.rs (ADR-0056 Z3). */
export const MATCHING_CAPS = {
  trialUniqueKeys: 20,
  massRunUniqueKeys: 200,
  retrievalShortlistPerKey: 40,
  llmCandidatesPerKey: 10,
  localTargetUniverseRows: 10000,
  parallelLlmRequests: 2,
  llmRetriesPerRequest: 1,
  maxLlmCallsPerRun: 220,
} as const;
