/** Build a typed Host invoke helper from an explicit HostClient (ADR-0055). */
import type { HostClient } from "../ports/hostClient";
import {
  normalizeHostReject,
  unpackInvokeReply,
  type InvokeReply,
} from "./hostRpc";

export type Invoker = <T>(command: string, args?: Record<string, unknown>) => Promise<T>;

/**
 * Application-facing invoke: unpacks ADR-0029 envelopes and normalizes errors.
 * Does not touch dialogs, Electron, or global platform state.
 */
export function createInvoker(client: HostClient): Invoker {
  return async function invoke<T>(command: string, args?: Record<string, unknown>): Promise<T> {
    try {
      const reply = await client.invoke<InvokeReply<T> | T>(command, args ?? {});
      return unpackInvokeReply(reply);
    } catch (error: unknown) {
      throw normalizeHostReject(error);
    }
  };
}
