/**
 * orchestration: async mirror of the Rust Join↔Mapping binding index (`mapping_apply_plan`
 * `joinBindings`, ADR-0056). Sync render-time readers filter this list instead of re-walking the
 * graph in TypeScript. While a request is in flight the previous index is kept (never invented).
 */
import { useEffect, useRef, useState } from "react";
import type { JoinBindingProbe, JoinMapBinding } from "@dwhforge/contracts";
import type { Project } from "../types/pipeline";
import { mappingServiceFor } from "./bridge";

const EMPTY: JoinMapBinding[] = [];

/** presentation: exact Join coordinates → bound map id (left-probe index entry). */
export function boundMapIdForJoin(
  bindings: readonly JoinMapBinding[],
  join: { hostQueryId: string; joinStepIndex: number; rightQueryId: string },
): string | null {
  return bindings.find(b => b.hostQueryId === join.hostQueryId && b.joinStepIndex === join.joinStepIndex
    && b.rightQueryId === join.rightQueryId)?.mapId ?? null;
}

/** presentation: pick the probe fields out of a Join context (no domain decision). */
export function joinBindingProbe(ctx: Pick<JoinBindingProbe, "hostQueryId" | "joinStepIndex" | "rightQueryId" | "leftOn" | "rightOn" | "probeSide">): JoinBindingProbe {
  return { hostQueryId: ctx.hostQueryId, joinStepIndex: ctx.joinStepIndex, rightQueryId: ctx.rightQueryId,
    leftOn: ctx.leftOn, rightOn: ctx.rightOn, ...(ctx.probeSide ? { probeSide: ctx.probeSide } : {}) };
}

export function useJoinMapBindings(project: Project): JoinMapBinding[] {
  const [bindings, setBindings] = useState<JoinMapBinding[]>(EMPTY);
  const seq = useRef(0);
  const queries = project.workspace.queries;
  useEffect(() => {
    const mine = ++seq.current;
    // Debounce: graph edits are bursty; the index is only a presentation filter.
    const timer = setTimeout(() => {
      void mappingServiceFor().apply.joinBindings(project).then(next => {
        if (seq.current === mine) setBindings(next);
      }).catch(() => {
        if (seq.current === mine) setBindings(EMPTY);
      });
    }, 120);
    return () => clearTimeout(timer);
    // The index depends on query steps only; map rows are stripped by the service.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [queries, project.workspace.key_maps?.length]);
  return bindings;
}
