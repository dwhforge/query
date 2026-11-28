/** Build a typed Host invoke helper from an explicit HostClient (ADR-0055 / ADR-0056). */
import type { HostClient } from "../ports/hostClient";
import { normalizeHostReject } from "./hostRpc";

/**
 * Host invoke helper. `args` is a structured object (including generated
 * contract DTOs such as SaveProjectArgs / KeyMapWhArgs) — not an unchecked
 * `Record` erase of domain payloads (ADR-0056 Phase 0.1).
 */
export type Invoker = <T>(command: string, args?: object) => Promise<T>;

/**
 * Application-facing invoke over a HostClient that already returns **decoded**
 * payloads. Normalizes thrown transport/domain errors to HostRpcError.
 * Does not unpack envelopes — adapters own that (ADR-0056). Does not touch
 * dialogs, Electron, or global platform state.
 */
export function createInvoker(client: HostClient): Invoker {
  return async function invoke<T>(command: string, args?: object): Promise<T> {
    try {
      return await client.invoke<T>(command, args ?? {});
    } catch (error: unknown) {
      throw normalizeHostReject(error);
    }
  };
}
