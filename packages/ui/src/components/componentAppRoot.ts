import { fileURLToPath } from "node:url";

/** Absolute path to `packages/ui` for component harnesses (cwd-independent). */
export const COMPONENT_APP_ROOT = fileURLToPath(new URL("../..", import.meta.url));
