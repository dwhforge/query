import type { Project, QueryDef, TransformationStep, Workspace } from "../models/pipeline";
import type { GraphProjection } from "@dwhforge/contracts";
import { assertGraphEvidence, isGraphEvidenceFor, stepEdges, walkUpstreamFromProjection } from "./graphEvidence";

/** Renderer-only selection, never a project document or an execution scheduler. */
export type QueryContext = {
  projectUid: string | undefined;
  queryId: string | null;
  stepIndex: number | null;
  view: string;
  mode: string;
  workspace: Workspace;
  connections?: Project["connections"];
  sources?: Project["sources"];
  projectFile?: string;
  revision: number;
};
export type QueryContextInput = Omit<QueryContext, "revision">;

export function transitionQueryContext(previous: QueryContext | null, input: QueryContextInput, explicitNavigation = false): QueryContext {
  if (!explicitNavigation && previous && previous.projectUid === input.projectUid && previous.queryId === input.queryId &&
    previous.stepIndex === input.stepIndex && previous.view === input.view &&
    previous.mode === input.mode && previous.workspace === input.workspace &&
    previous.connections === input.connections && previous.sources === input.sources &&
    previous.projectFile === input.projectFile) return previous;
  return { ...input, revision: (previous?.revision ?? 0) + 1 };
}

/** Also check live project state: refs can change before the next renderer update. */
export function isCurrentQueryContext(
  captured: QueryContext, current: QueryContext | null, project: Project, projectFile: string | null | undefined,
): boolean {
  return captured === current && captured.projectUid === project.project_uid &&
    captured.workspace === project.workspace && captured.connections === project.connections &&
    captured.sources === project.sources && captured.projectFile === (projectFile ?? undefined);
}

export type { JoinNavigationTarget } from "../matching/navigationTypes";
import type { JoinNavigationTarget } from "../matching/navigationTypes";

/**
 * Revision token of the Join's prefix and its upstream definitions. Dependency membership is
 * Rust evidence (`graph.edges`); only definitions are read from the workspace for equality.
 * Query-backed Mapping edges are excluded: acknowledged map edits still allow result inspection.
 */
function joinInputRevision(workspace: Workspace, host: QueryDef, index: number, graph: GraphProjection): string | null {
  const step = host.steps[index];
  if (step?.type !== "Join") return null;
  const steps = host.steps.slice(0, index + 1);
  const roots = stepEdges(graph, host.id)
    .filter(edge => edge.stepIndex <= index && edge.kind !== "queryMap").map(edge => edge.toId);
  const byId = new Map(workspace.queries.map(q => [q.id, q]));
  const definitions: [string, TransformationStep[]][] = [];
  for (const { id, declared } of walkUpstreamFromProjection(graph, roots, { includeQueryMaps: false, excluded: [host.id] })) {
    const query = declared ? byId.get(id) : undefined;
    if (!query) return null;
    definitions.push([id, query.steps]);
  }
  return JSON.stringify([steps, definitions]);
}

/** Requires Rust graph evidence for `project.workspace`; stale/missing evidence throws. */
export function captureJoinTarget(
  project: Project, hostQueryId: string, joinStepIndex: number, graph: GraphProjection | null | undefined,
): JoinNavigationTarget | null {
  assertGraphEvidence(graph, project.workspace);
  const host = project.workspace.queries.find((q) => q.id === hostQueryId);
  const inputRevision = host && joinInputRevision(project.workspace, host, joinStepIndex, graph!);
  return inputRevision ? { projectUid: project.project_uid, hostQueryId, joinStepIndex, inputRevision } : null;
}

/** Explicit refusal (never a guess) when evidence is not current for this revision. */
export function joinTargetUnavailable(
  project: Project, target: JoinNavigationTarget | null | undefined, graph: GraphProjection | null | undefined,
): string | null {
  if (!target) return "Original Join unavailable: this session has no Lens target.";
  if (target.projectUid !== project.project_uid) return "Original Join unavailable: the project has changed.";
  if (!isGraphEvidenceFor(graph, project.workspace)) {
    return "Original Join unavailable: Rust graph evidence is not current for this project revision yet.";
  }
  const current = captureJoinTarget(project, target.hostQueryId, target.joinStepIndex, graph);
  return current?.inputRevision === target.inputRevision ? null :
    "Original Join unavailable: its query or Join inputs were removed or changed. Open matching again from the intended Join.";
}

export type QueryDestination = {
  query: QueryDef;
  stepIndex: number | null;
  step: TransformationStep | undefined;
  view?: "data" | "model";
  lens?: boolean;
  focusLens?: boolean;
};
export type OpenQueryOptions = Pick<QueryDestination, "view" | "lens" | "focusLens"> & { stepIndex?: number | null };

export function resolveQueryDestination(workspace: Workspace, queryId: string, options: OpenQueryOptions = {}): QueryDestination | null {
  const query = workspace.queries.find((q) => q.id === queryId);
  if (!query) return null;
  const index = options.stepIndex === undefined ? (query.steps.length ? query.steps.length - 1 : null) : options.stepIndex;
  if (index !== null && (!Number.isInteger(index) || index < 0 || !query.steps[index])) return null;
  return { ...options, query, stepIndex: index, step: index === null ? undefined : query.steps[index] };
}

/** Explicit, tiny scenario owner. Ports apply effects; no bus/store/React dependency. */
export function createQueryNavigation(ports: {
  project: () => Project;
  select: (destination: QueryDestination) => void;
  openMapping: (mapId: string) => void;
  openMatching: (sessionId: string) => void;
  /** Rust graph evidence for exactly this workspace revision (async Host call). */
  graph: (workspace: Workspace) => Promise<GraphProjection>;
}) {
  return {
    openQuery(queryId: string, options?: OpenQueryOptions): boolean {
      const destination = resolveQueryDestination(ports.project().workspace, queryId, options);
      if (!destination) return false;
      ports.select(destination);
      return true;
    },
    async inspectJoin(target: JoinNavigationTarget | null | undefined, options: OpenQueryOptions = {}): Promise<boolean> {
      const project = ports.project();
      const graph = await ports.graph(project.workspace);
      // The project may change while evidence is in flight; judge only what Rust described.
      if (ports.project().workspace !== project.workspace) return false;
      if (joinTargetUnavailable(project, target, graph) || !target) return false;
      const destination = resolveQueryDestination(project.workspace, target.hostQueryId,
        { ...options, stepIndex: target.joinStepIndex, view: "data", lens: true });
      if (!destination) return false;
      ports.select(destination);
      return true;
    },
    openMapping(mapId: string): boolean {
      if (!ports.project().workspace.key_maps?.some((m) => m.id === mapId)) return false;
      ports.openMapping(mapId);
      return true;
    },
    openMatching(sessionId: string) { ports.openMatching(sessionId); },
  };
}
