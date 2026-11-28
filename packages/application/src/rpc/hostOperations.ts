/**
 * Host RPC operations used by Application workflows (ADR-0055).
 * Construct via createHostOperations(hostClient) — no global platform.
 */
import type {
  ConnectionDef,
  PreviewResult,
  Project,
  SourceDef,
  Workspace,
} from "../models/pipeline";
import type { HostClient } from "../ports/hostClient";
import {
  saveProjectArgs,
  toWireConnectionDef,
  toWireSourceDef,
  toWireWorkspace,
} from "../wire/toWire";
import { createInvoker, type Invoker } from "./createInvoker";

export type ProjectRefContext = {
  projectFile?: string | null;
  projectUid?: string;
  references?: Project["references"];
  connectionBindings?: Project["connection_bindings"];
  executionEngine?: Project["execution_engine"] | Project["target_dialect"];
};

export function projectRefContext(project: Project): ProjectRefContext {
  return {
    projectFile: project.root_path,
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
  loadProject(path: string, remember?: boolean): Promise<Project>;
  /** Desktop save path (updates last-opened when remember semantics apply in Host). */
  saveProject(path: string, project: Project): Promise<Project>;
  /** CLI / tool save path — does not touch Electron last-opened. */
  saveProjectTool(path: string, project: Project): Promise<Project>;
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
      return invoke<Project>("load_project", { path, remember });
    },
    saveProject(path, project) {
      return invoke<Project>("save_project", saveProjectArgs(path, project));
    },
    saveProjectTool(path, project) {
      // Same wire document as save_project; Host command differs for last-opened policy.
      return invoke<Project>("save_project_tool", saveProjectArgs(path, project));
    },
    previewWorkspace(workspace, connections = [], sources = [], projectRef, opts) {
      return invoke<PreviewResult>("preview_workspace", {
        workspace: toWireWorkspace(workspace),
        connections: connections.map(toWireConnectionDef),
        sources: sources.map(toWireSourceDef),
        ...refArgs(projectRef),
        rowLimit: opts?.rowLimit,
        fullPreview: opts?.fullPreview === true,
      });
    },
    describeWorkspace(workspace, connections = [], sources = [], projectRef) {
      return invoke<PreviewResult>("describe_workspace", {
        workspace: toWireWorkspace(workspace),
        connections: connections.map(toWireConnectionDef),
        sources: sources.map(toWireSourceDef),
        ...refArgs(projectRef),
      });
    },
    joinDiagnostics(workspace, hostQueryId, joinStepIndex, connections = [], sources = [], projectRef) {
      return invoke("join_diagnostics", {
        workspace: toWireWorkspace(workspace),
        hostQueryId,
        joinStepIndex,
        connections: connections.map(toWireConnectionDef),
        sources: sources.map(toWireSourceDef),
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
