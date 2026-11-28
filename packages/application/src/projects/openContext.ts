/**
 * Authoritative open-project session composition (ADR-0056 Phase 1a).
 * Path never lives on `Project`; consume Host-generated `ProjectContext`.
 */
export type { ProjectContext } from "@dwhforge/contracts";
import type { Project, ProjectContext } from "@dwhforge/contracts";

/** Build session context. Prefer Host load/save responses over hand-assembly. */
export function projectContext(
  project: Project,
  rootPath?: string | null,
): ProjectContext {
  return rootPath
    ? { project, rootPath }
    : { project };
}

export function contextProject(ctx: ProjectContext): Project {
  return ctx.project;
}

export function contextRootPath(ctx: ProjectContext): string | null {
  return ctx.rootPath ?? null;
}
