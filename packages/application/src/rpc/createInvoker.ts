/** Build a typed Host invoke helper from an explicit HostClient (ADR-0055 / ADR-0056). */
import type { HostClient } from "../ports/hostClient";
import { normalizeHostReject } from "./hostRpc";
import type { TypedInvoker } from "./typedInvoke";

/**
 * Dynamic escape hatch: explicit result type `T`, string command, untyped args.
 * ONLY for legacy UI bridge call sites whose payload types are not yet derived from
 * the Rust catalog (see `UNTYPED_HOST_COMMAND_TYPES` in contracts and the exception
 * register in docs/plans/zero-manual-domain-mapping-audit.md). New code uses
 * {@link TypedInvoker}.
 */
export type DynamicInvoker = <T>(command: string, args?: object) => Promise<T>;
/** @deprecated Use {@link TypedInvoker}; kept for legacy bridge call sites. */
export type Invoker = DynamicInvoker;

/**
 * Application-facing typed invoke over a HostClient that already returns **decoded**
 * payloads. Normalizes thrown transport/domain errors to HostRpcError.
 * Does not unpack envelopes — adapters own that (ADR-0056). Does not touch
 * dialogs, Electron, or global platform state.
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

/** Same normalization, string-typed. Single documented cast: typed → dynamic. */
export function createDynamicInvoker(client: HostClient): DynamicInvoker {
  const typed = createInvoker(client);
  return ((command: string, args?: object) =>
    (typed as unknown as DynamicInvoker)(command, args)) as DynamicInvoker;
}
