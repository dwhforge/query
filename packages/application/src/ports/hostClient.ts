/** Platform-independent Host RPC port (ADR-0055). No dialogs or Electron APIs. */
export interface HostClient {
  invoke<T>(command: string, args?: Record<string, unknown>): Promise<T>;
}
