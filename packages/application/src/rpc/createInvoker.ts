/** Build a typed Host invoke helper from an explicit HostClient (ADR-0055 / ADR-0056). */
import type { HostClient } from "../ports/hostClient";
import { normalizeHostReject } from "./hostRpc";
import type { TypedInvoker } from "./typedInvoke";

/**
 * Application-facing typed invoke over a HostClient that already returns **decoded**
 * payloads. Normalizes thrown transport/domain errors to HostRpcError.
 * Does not unpack envelopes — adapters own that (ADR-0056). Does not touch
 * dialogs, Electron, or global platform state.
 *
 * Command names and request/response types come from the generated
 * `HostCommandMap` — there is no public dynamic escape hatch.
 */
export function createInvoker(client: HostClient): TypedInvoker {
  return async function invoke(command, args) {
    try {
      return await client.invoke(command, (args ?? {}) as never);
    } catch (error: unknown) {
      throw normalizeHostReject(error);
    }
  };
}
