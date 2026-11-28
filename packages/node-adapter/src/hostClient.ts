/** Platform-independent Host RPC port shape (ADR-0055). Implemented by HostProcess. */
export interface HostClient {
  invoke<T>(command: string, args?: Record<string, unknown>): Promise<T>;
}
