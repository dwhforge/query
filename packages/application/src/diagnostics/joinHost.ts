/** Join prepare / diagnostics wire shapes + hints (ADR-0055). */

export type JoinPrepareResult = {
  fingerprint: string;
  host_query_id: string;
  join_step_index: number;
  right_query_id: string;
  left_on: string[];
  right_on: string[];
  left_rows: number;
  right_rows: number;
  reused: boolean;
  left_expensive: boolean;
  right_expensive: boolean;
  left_materialized: boolean;
  right_materialized: boolean;
};

export type JoinPrepareStatus = {
  prepared: boolean;
  fingerprint?: string | null;
  host_query_id?: string | null;
  join_step_index?: number | null;
  left_rows?: number | null;
  right_rows?: number | null;
  left_expensive?: boolean | null;
  right_expensive?: boolean | null;
  left_materialized?: boolean | null;
  right_materialized?: boolean | null;
  stale: boolean;
};

export type JoinPrepareProgress = {
  active: boolean;
  fraction: number;
  stage: string;
  message: string;
  leftExpensive?: boolean | null;
  rightExpensive?: boolean | null;
};

export type JoinDiagSample = {
  columns: { name: string; type: string }[];
  rows: unknown[][];
  sample_rows: number;
  total_count: number;
};

export type JoinDiagnostics = {
  host_query_id: string;
  join_step_index: number;
  right_query_id: string;
  left_on: string[];
  right_on: string[];
  sample_limit: number;
  left_count: number;
  right_count: number;
  output_count: number;
  unmatched_left_count: number;
  unmatched_right_count: number;
  fanout_left_count: number;
  right_dup_key_group_count: number;
  unmatched_left: JoinDiagSample;
  unmatched_right: JoinDiagSample;
  fanout_pairs: JoinDiagSample;
  right_dup_keys: JoinDiagSample;
  sql_counts: string;
};

export type JoinDiagKind =
  | "left"
  | "right"
  | "output"
  | "unmatched_left"
  | "unmatched_right"
  | "fanout"
  | "right_dups";

/** Progress strip state shared by Join prepare (UI renders OpProgress). */
export type OpProgressKind = "export" | "parse" | "build" | "prepare" | "quality";
export type OpProgressState = {
  kind: OpProgressKind;
  phase: string;
  percent?: number | null;
};

export function formatJoinPrepareHint(
  r: Pick<
    JoinPrepareResult,
    | "reused"
    | "left_expensive"
    | "right_expensive"
    | "left_materialized"
    | "right_materialized"
    | "left_rows"
    | "right_rows"
  >,
): string {
  const side = (expensive: boolean, mat: boolean, rows: number) =>
    mat ? `${rows.toLocaleString()} rows` : expensive ? "built on the fly" : "direct read";
  return `${r.reused ? "Ready" : "Loaded"} · ${side(r.left_expensive, r.left_materialized, r.left_rows)} / ${side(r.right_expensive, r.right_materialized, r.right_rows)}`;
}

export function formatJoinPrepareStatusHint(s: JoinPrepareStatus): string {
  const side = (
    expensive: boolean | null | undefined,
    mat: boolean | null | undefined,
    rows: number | null | undefined,
  ) => {
    if (mat) return `${Number(rows ?? 0).toLocaleString()} rows`;
    if (expensive === false) return "direct read";
    if (expensive) return "built on the fly";
    return Number(rows ?? 0).toLocaleString();
  };
  return `Ready · ${side(s.left_expensive, s.left_materialized, s.left_rows)} / ${side(s.right_expensive, s.right_materialized, s.right_rows)}`;
}
