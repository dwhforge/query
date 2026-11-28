/** Build a typed Host invoke helper from an explicit HostClient (ADR-0055 / ADR-0056). */
import type { HostClient } from "../ports/hostClient";
import { normalizeHostReject } from "./hostRpc";

export type Invoker = <T>(command: string, args?: Record<string, unknown>) => Promise<T>;

/**
 * Application-facing invoke over a HostClient that already returns **decoded**
 * payloads. Normalizes thrown transport/domain errors to HostRpcError.
 * Does not unpack envelopes — adapters own that (ADR-0056). Does not touch
 * dialogs, Electron, or global platform state.
 */
export function createInvoker(client: HostClient): Invoker {
  return async function invoke<T>(command: string, args?: Record<string, unknown>): Promise<T> {
    try {
      return await client.invoke<T>(command, args ?? {});
    } catch (error: unknown) {
      throw normalizeHostReject(error);
    }
  };
}
