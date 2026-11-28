/** Join prepare / diagnostics wire shapes + hints (ADR-0055 / ADR-0056 Z3). */

export type {
  JoinPrepareResult,
  JoinPrepareStatus,
  JoinPrepareProgress,
  JoinDiagSample,
  JoinDiagnostics,
} from "@dwhforge/contracts";
import type { JoinPrepareResult, JoinPrepareStatus } from "@dwhforge/contracts";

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
