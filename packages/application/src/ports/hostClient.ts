/**
 * Platform-independent Host RPC port (ADR-0055 / ADR-0056).
 * No dialogs or Electron APIs.
 *
 * `invoke` MUST return a **decoded application payload** — never a transport
 * envelope (`{ ok, result }` / `{ ok: false, message, errorDetail }`).
 * Concrete adapters (Node HostProcess, Electron platform wrapper) unwrap
 * envelopes and surface structured failures as thrown errors.
 */
export interface HostClient {
  /**
   * Args may be generated contract DTOs (SaveProjectArgs, KeyMapWhArgs, …).
   * Adapters serialize them as JSON; prefer structured objects over erased maps.
   */
  invoke<T>(command: string, args?: object): Promise<T>;
}
