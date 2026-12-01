import type { Project, Workspace, PreviewResult } from "../models/pipeline";
import { projectRefContext, type HostOperations } from "../rpc/hostOperations";
import { isHostCancelled } from "../rpc/hostRpc";
import { createRequestGen, nextRequestGen, isCurrentRequest } from "../lib/requestGen";
import {
  preparePreviewTransport, previewTransportNeedsEvidence, PREVIEW_SAMPLE_LIMIT, type HeavyPreviewMode,
} from "../lib/previewTransport";
import type { PreviewPhase } from "../preview/previewState";
import type { GraphProjection } from "@dwhforge/contracts";
import type { GraphEvidenceRequest } from "./graphEvidence";

/** Ephemeral execution input. App still owns selection and Join scope construction. */
export type QueryPreviewInput = {
  project: Project;
  /** Open-file path from ProjectContext — never stored on Project. */
  projectFile?: string | null;
  workspace: Workspace | null;
  enabled: boolean;
  surface: string;
};
export type QueryPreviewState = {
  input: QueryPreviewInput | null;
  result: PreviewResult | null;
  phase: PreviewPhase;
  mode: HeavyPreviewMode;
  loading: boolean;
};
export interface QueryPreviewPorts {
  current(): QueryPreviewInput;
  preview: HostOperations["previewWorkspace"];
  /** Rust graph evidence for exactly this workspace revision (async; never a local walk). */
  graphEvidence(workspace: Workspace, request: GraphEvidenceRequest): Promise<GraphProjection>;
  /** Already-fetched evidence for exactly this revision/roots, or null (lets Preview start without a round trip). */
  peekGraphEvidence?(workspace: Workspace, request: GraphEvidenceRequest): GraphProjection | null;
  cancel(): Promise<unknown>;
  clientError(message: string | null): void;
}
export interface PreviewClock {
  set(callback: () => void, delay: number): unknown;
  clear(timer: unknown): void;
}
const clock: PreviewClock = {
  set: (callback, delay) => setTimeout(callback, delay),
  clear: (timer) => clearTimeout(timer as ReturnType<typeof setTimeout>),
};
const idle = (): QueryPreviewState => ({ input: null, result: null, phase: "idle", mode: "sample", loading: false });

/** Query Data only, not a scheduler for diagnostics/Matching or a second host lane. */
export class QueryPreviewController {
  private generation = createRequestGen();
  // The current immutable execution scope owns at most two results (sample/full).
  // A reconstructed scope may miss the cache; it must never reuse another scope's data.
  private cache: Partial<Record<HeavyPreviewMode, PreviewResult>> = {};
  private cacheOwner: QueryPreviewInput | null = null;
  private timer: unknown = null;
  private state = idle();
  private listeners = new Set<() => void>();

  constructor(private ports: QueryPreviewPorts, private timers: PreviewClock = clock) {}
  getSnapshot = () => this.state;
  subscribe = (listener: () => void) => {
    this.listeners.add(listener);
    return () => { this.listeners.delete(listener); };
  };
  private publish(state: QueryPreviewState) {
    this.state = state;
    this.listeners.forEach((listener) => listener());
  }
  private clearTimer() {
    if (this.timer !== null) this.timers.clear(this.timer);
    this.timer = null;
  }
  /** Also used for effect cleanup/unmount. Does not interrupt another host owner. */
  invalidate = () => {
    this.clearTimer();
    nextRequestGen(this.generation);
  };
  private isCurrent(input: QueryPreviewInput, request: number) {
    return isCurrentRequest(this.generation, request) && this.ports.current() === input;
  }
  private validateCache(input: QueryPreviewInput) {
    const previous = this.cacheOwner;
    const old = previous?.project;
    const project = input.project;
    if (!old || previous?.workspace !== input.workspace || previous.projectFile !== input.projectFile ||
      old.workspace !== project.workspace || old.connections !== project.connections || old.sources !== project.sources ||
      old.project_uid !== project.project_uid || old.references !== project.references ||
      old.connection_bindings !== project.connection_bindings || old.execution_engine !== project.execution_engine ||
      old.target_dialect !== project.target_dialect) this.cache = {};
    this.cacheOwner = input;
  }
  /** Actual input/availability changes schedule; QueryContext revisions do not. */
  autoPreview = () => {
    this.invalidate();
    const input = this.ports.current();
    this.validateCache(input);
    this.publish({ ...idle(), input, phase: input.workspace ? "queued" : "idle" });
    if (!input.enabled || !input.workspace) return;
    this.timer = this.timers.set(() => {
      this.timer = null;
      if (this.ports.current() === input) void this.run("sample");
    }, 150);
  };
  run = async (mode: HeavyPreviewMode = "sample") => {
    this.invalidate();
    const input = this.ports.current();
    const ws = input.workspace;
    if (!ws) return;
    this.validateCache(input);
    const request = nextRequestGen(this.generation);
    const base = { input, result: null, phase: "running" as const, mode, loading: true };
    this.publish(base);
    try {
      // Evidence is only needed when some Mapping carries rows to trim; absent/failed evidence
      // refuses the preview rather than guessing which rows to strip.
      const evidenceRequest = { upstreamRoots: ws.focus_query_id ? [ws.focus_query_id] : [] };
      const cachedGraph = previewTransportNeedsEvidence(ws) ? this.ports.peekGraphEvidence?.(ws, evidenceRequest) ?? null : null;
      const graph = cachedGraph ?? (previewTransportNeedsEvidence(ws) ? await this.ports.graphEvidence(ws, evidenceRequest) : null);
      if (!this.isCurrent(input, request)) return;
      const transport = preparePreviewTransport(ws, graph);
      const heavy = transport.heavy;
      const cached = heavy ? this.cache[mode] : undefined;
      if (cached) {
        this.publish({ ...base, result: cached, phase: "ready", loading: false });
        this.ports.clientError(null);
        return;
      }
      const result = await this.ports.preview(transport.workspace,
        input.project.connections ?? [], input.project.sources ?? [],
        projectRefContext(input.project, input.projectFile),
        mode === "full" ? { fullPreview: true } : { rowLimit: PREVIEW_SAMPLE_LIMIT });
      if (!this.isCurrent(input, request)) return;
      if (heavy) this.cache[mode] = result;
      this.publish({ ...base, result, phase: "ready", loading: false });
      this.ports.clientError(null);
    } catch (error) {
      if (!this.isCurrent(input, request)) return;
      if (isHostCancelled(error)) {
        this.publish({ ...base, phase: "cancelled", loading: false });
        // Newest-wins cancel is not a user-facing failure (ADR-0031).
        this.ports.clientError(null);
        return;
      }
      this.publish({ ...base, phase: "error", loading: false });
      const msg =
        error instanceof Error
          ? error.message
          : typeof error === "string"
            ? error
            : String(error);
      this.ports.clientError(msg);
    }
  };
  refresh = () => {
    this.cache = {};
    return this.run(this.state.mode);
  };
  /** Analysis takes the lane; its owner separately invokes existing host cancel. */
  preempt = () => {
    this.invalidate();
    this.publish({ ...this.state, loading: false,
      phase: this.state.loading || this.state.phase === "queued" ? "cancelled" : this.state.phase });
  };
  cancel = () => {
    this.invalidate();
    if (this.state.loading || this.state.phase === "queued") {
      this.publish({ ...this.state, result: null, phase: "cancelled", loading: false });
    }
    void this.ports.cancel().catch(() => {});
  };
  /** One replacement-only reset; no document, Mapping or Matching mutation. */
  reset = () => {
    this.invalidate();
    this.cache = {};
    this.cacheOwner = null;
    this.publish(idle());
  };
}