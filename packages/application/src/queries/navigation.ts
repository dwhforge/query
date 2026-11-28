import type { QueryDef, TransformationStep, Workspace } from "../models/pipeline";

export type OpenQueryOptions = {
  stepIndex?: number | null;
  view?: string;
  mode?: string;
};

export type QueryDestination = OpenQueryOptions & {
  query: QueryDef;
  stepIndex: number | null;
  step?: TransformationStep;
};

/** Resolve a navigation intent against a committed workspace snapshot. */
export function resolveQueryDestination(
  workspace: Workspace,
  queryId: string,
  options: OpenQueryOptions = {},
): QueryDestination | null {
  const query = workspace.queries.find((q) => q.id === queryId);
  if (!query) return null;
  const index =
    options.stepIndex === undefined
      ? query.steps.length
        ? query.steps.length - 1
        : null
      : options.stepIndex;
  if (index !== null && (!Number.isInteger(index) || index < 0 || !query.steps[index])) return null;
  return {
    ...options,
    query,
    stepIndex: index,
    step: index === null ? undefined : query.steps[index],
  };
}
