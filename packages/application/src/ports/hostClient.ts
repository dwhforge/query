/**
 * Platform-independent Host RPC port (ADR-0055 / ADR-0056).
 * No dialogs or Electron APIs.
 *
 * `invoke` MUST return a **decoded application payload** — never a transport
 * envelope (`{ ok, result }` / `{ ok: false, message, errorDetail }`).
 * Concrete adapters (Node HostProcess, Electron platform wrapper) unwrap
 * envelopes and surface structured failures as thrown errors.
 *
 * The primary API is {@link TypedInvoker}: command names and request/response
 * types are generated from the Rust command catalog. Adapters implement the
 * looser {@link WireInvoke} (`<T>(string, object)`), which is assignable here.
 */
import type { TypedInvoker } from "../rpc/typedInvoke";

export type { TypedInvoker, WireInvoke } from "../rpc/typedInvoke";

export interface HostClient {
  readonly invoke: TypedInvoker;
}
