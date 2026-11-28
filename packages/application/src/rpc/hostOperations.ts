/**
 * Host RPC operations used by Application workflows (ADR-0055 / ADR-0056 Z1).
 * Construct via createHostOperations(hostClient) — no global platform.
 * Desktop bridge and CLI should reuse these for save/load/preview/describe.
 */
import type {
  ConnectionDef,
  PreviewResult,
  Project,
  ProjectContext,
  SourceDef,
  Workspace,
} from "../models/pipeline";
import type { HostClient } from "../ports/hostClient";
import { saveProjectArgs } from "./hostArgs";
import { createInvoker, type Invoker } from "./createInvoker";

export type ProjectRefContext = {
  projectFile?: string | null;
  projectUid?: string;
  references?: Project["references"];
  connectionBindings?: Project["connection_bindings"];
  executionEngine?: Project["execution_engine"] | Project["target_dialect"];
};

/** Session path is passed explicitly — never read from `Project`. */
export function projectRefContext(
  project: Project,
  rootPath?: string | null,
): ProjectRefContext {
  return {
    projectFile: rootPath ?? undefined,
    projectUid: project.project_uid,
    references: project.references ?? [],
    connectionBindings: project.connection_bindings ?? [],
    executionEngine: project.execution_engine ?? project.target_dialect,
  };
}

function refArgs(projectRef?: ProjectRefContext): Record<string, unknown> {
  return {
    projectFile: projectRef?.projectFile,
    projectUid: projectRef?.projectUid,
    references: projectRef?.references ?? [],
    connectionBindings: projectRef?.connectionBindings ?? [],
    executionEngine: projectRef?.executionEngine,
  };
}

export type PreviewWorkspaceOpts = {
  rowLimit?: number;
  fullPreview?: boolean;
};

export type HostOperations = {
  readonly invoke: Invoker;
  readonly client: HostClient;
  projectRefContext: typeof projectRefContext;
  loadProject(path: string, remember?: boolean): Promise<ProjectContext>;
  /** Desktop save path (updates last-opened when remember semantics apply in Host). */
  saveProject(path: string, project: Project): Promise<ProjectContext>;
  /** CLI / tool save path — does not touch Electron last-opened. */
  saveProjectTool(path: string, project: Project): Promise<ProjectContext>;
  previewWorkspace(
    workspace: Workspace,
    connections?: ConnectionDef[],
    sources?: SourceDef[],
    projectRef?: ProjectRefContext,
    opts?: PreviewWorkspaceOpts,
  ): Promise<PreviewResult>;
  describeWorkspace(
    workspace: Workspace,
    connections?: ConnectionDef[],
    sources?: SourceDef[],
    projectRef?: ProjectRefContext,
  ): Promise<PreviewResult>;
  joinDiagnostics(
    workspace: Workspace,
    hostQueryId: string,
    joinStepIndex: number,
    connections?: ConnectionDef[],
    sources?: SourceDef[],
    projectRef?: ProjectRefContext,
  ): Promise<Record<string, unknown>>;
  exportDbt(args: Record<string, unknown>): Promise<{ path: string; files: string[]; dbt_parse_ok: boolean }>;
  cancelRunningQuery(): Promise<boolean>;
};

export function createHostOperations(client: HostClient): HostOperations {
  const invoke = createInvoker(client);
  return {
    invoke,
    client,
    projectRefContext,
    loadProject(path, remember = false) {
      return invoke<ProjectContext>("load_project", { path, remember });
    },
    saveProject(path, project) {
      return invoke<ProjectContext>("save_project", saveProjectArgs(path, project));
    },
    saveProjectTool(path, project) {
      return invoke<ProjectContext>("save_project_tool", saveProjectArgs(path, project));
    },
    previewWorkspace(workspace, connections = [], sources = [], projectRef, opts) {
      return invoke<PreviewResult>("preview_workspace", {
        workspace,
        connections,
        sources,
        ...refArgs(projectRef),
        rowLimit: opts?.rowLimit,
        fullPreview: opts?.fullPreview === true,
      });
    },
    describeWorkspace(workspace, connections = [], sources = [], projectRef) {
      return invoke<PreviewResult>("describe_workspace", {
        workspace,
        connections,
        sources,
        ...refArgs(projectRef),
      });
    },
    joinDiagnostics(workspace, hostQueryId, joinStepIndex, connections = [], sources = [], projectRef) {
      return invoke("join_diagnostics", {
        workspace,
        hostQueryId,
        joinStepIndex,
        connections,
        sources,
        ...refArgs(projectRef),
      });
    },
    exportDbt(args) {
      return invoke("export_dbt", args);
    },
    cancelRunningQuery() {
      return invoke<boolean>("cancel_running_query", {});
    },
  };
}
