/** Deliberate Application SDK entry (ADR-0055). Explicit host; no React / global platform. */
import type { HostClient } from "./ports/hostClient";
import { createHostOperations, type HostOperations } from "./rpc/hostOperations";
import { createQueryEditingService, type QueryEditingService } from "./queries/service";
import type { Project } from "./models/pipeline";

export type ApplicationOptions = {
  host: HostClient;
};

export type Application = {
  readonly host: HostOperations;
  /** Bind Query Editing (Rust `query_edit`) to this Host and an explicit project snapshot. */
  queries: {
    edit(project: Project): QueryEditingService;
  };
};

export function createApplication(options: ApplicationOptions): Application {
  const host = createHostOperations(options.host);
  return {
    host,
    queries: {
      edit(project) {
        return createQueryEditingService(options.host, project);
      },
    },
  };
}
