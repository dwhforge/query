/**
 * Compile-time negative/positive checks for the typed Host client (ADR-0056).
 * Typechecked by `tsc -p packages/application` (not executed).
 */
import type { HostApiInfo, QueryEditResponse } from "@dwhforge/contracts";
import type { TypedInvoker } from "./typedInvoke";

declare const invoke: TypedInvoker;

export async function typedInvokeContract(): Promise<void> {
  const info: HostApiInfo = await invoke("host_api_info", {});
  void info.apiFingerprint;
  const edit: QueryEditResponse = await invoke("query_edit", {
    project: undefined as never,
    op: { op: "deriveQuery", queryId: "a" },
  });
  void edit;
  const cancelled: boolean = await invoke("cancel_running_query", {});
  void cancelled;

  // @ts-expect-error unknown command names are refused
  await invoke("no_such_command", {});
  // @ts-expect-error response type follows the catalog (not a boolean)
  const wrong: boolean = await invoke("host_api_info", {});
  void wrong;
  // @ts-expect-error request must match the generated QueryEditArgs
  await invoke("query_edit", { op: { op: "deriveQuery", queryId: "a" } });
  // @ts-expect-error op discriminants come from the generated QueryEditOp
  await invoke("query_edit", { project: undefined as never, op: { op: "dropEverything" } });
}
