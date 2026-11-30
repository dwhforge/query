/** Shim → @dwhforge/application (ADR-0055). Query Editing semantics live in Rust `query_edit` (ADR-0056). */
export {
  acceptQueryEditResult,
  type QueryEditingService,
  type QueryEditResult,
} from "@dwhforge/application";
export { queryEditingFor } from "../../lib/bridge";
