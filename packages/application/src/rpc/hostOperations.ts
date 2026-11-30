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
import type { JoinDiagnostics, JoinPrepareResult, JoinPrepareStatus, JoinPrepareProgress, LoadProjectArgs } from "@dwhforge/contracts";
import type { HostClient } from "../ports/hostClient";
import { saveProjectArgs } from "./hostArgs";
import { createDynamicInvoker, createInvoker, type DynamicInvoker } from "./createInvoker";
import type { TypedInvoker } from "./typedInvoke";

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

export function projectRefArgs(projectRef?: ProjectRefContext) {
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
  /** Primary API: command names + request/response from the generated Rust catalog. */
  readonly invoke: TypedInvoker;
  /** Legacy escape for UI bridge call sites not yet catalog-typed (exception register). */
  readonly invokeDynamic: DynamicInvoker;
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
  ): Promise<JoinDiagnostics>;
  prepareJoinInputs(workspace: Workspace, hostQueryId: string, joinStepIndex: number, connections?: ConnectionDef[], sources?: SourceDef[], force?: boolean, projectRef?: ProjectRefContext): Promise<JoinPrepareResult>;
  joinPrepareStatus(workspace: Workspace, hostQueryId: string, joinStepIndex: number, sources?: SourceDef[], connections?: ConnectionDef[], projectRef?: ProjectRefContext): Promise<JoinPrepareStatus>;
  joinPrepareProgress(): Promise<JoinPrepareProgress>;
  exportDbt(args: Record<string, unknown>): Promise<{ path: string; files: string[]; dbt_parse_ok: boolean }>;
  cancelRunningQuery(): Promise<boolean>;
};

export function createHostOperations(client: HostClient): HostOperations {
  const invoke = createInvoker(client);
  const invokeDynamic = createDynamicInvoker(client);
  return {
    invoke,
    invokeDynamic,
    loadProject(path, remember = false) {
      return invoke("load_project", { path, remember } satisfies LoadProjectArgs);
    },
    saveProject(path, project) {
      return invoke("save_project", saveProjectArgs(path, project));
    },
    saveProjectTool(path, project) {
      return invoke("save_project_tool", saveProjectArgs(path, project));
    },
    previewWorkspace(workspace, connections = [], sources = [], projectRef, opts) {
      return invoke("preview_workspace", {
        workspace,
        connections,
        sources,
        ...projectRefArgs(projectRef),
        rowLimit: opts?.rowLimit,
        fullPreview: opts?.fullPreview === true,
      });
    },
    describeWorkspace(workspace, connections = [], sources = [], projectRef) {
      return invoke("describe_workspace", {
        workspace,
        connections,
        sources,
        ...projectRefArgs(projectRef),
      });
    },
    joinDiagnostics(workspace, hostQueryId, joinStepIndex, connections = [], sources = [], projectRef) {
      return invoke("join_diagnostics", {
        workspace,
        hostQueryId,
        joinStepIndex,
        connections,
        sources,
        ...projectRefArgs(projectRef),
      });
    },
    prepareJoinInputs(workspace, hostQueryId, joinStepIndex, connections = [], sources = [], force = false, projectRef) {
      return invoke("prepare_join_inputs", { workspace, hostQueryId, joinStepIndex, connections, sources, force, ...projectRefArgs(projectRef) });
    },
    joinPrepareStatus(workspace, hostQueryId, joinStepIndex, sources = [], connections = [], projectRef) {
      return invoke("join_prepare_status", { workspace, hostQueryId, joinStepIndex, connections, sources, ...projectRefArgs(projectRef) });
    },
    joinPrepareProgress() {
      return invoke("join_prepare_progress");
    },
    exportDbt(args) {
      return invokeDynamic<{ path: string; files: string[]; dbt_parse_ok: boolean }>("export_dbt", args);
    },
    cancelRunningQuery() {
      return invoke("cancel_running_query", {});
    },
  };
}
