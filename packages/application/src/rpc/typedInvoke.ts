/**
 * Typed Host RPC (ADR-0029 / ADR-0056): command names, requests and responses come from
 * the Rust command catalog via generated `@dwhforge/contracts` (`commands.ts`).
 * No hand-maintained command table lives in Application.
 */
import type {
  HostCommandName,
  HostCommandRequest,
  HostCommandResponse,
} from "@dwhforge/contracts";

export type { HostCommandName, HostCommandRequest, HostCommandResponse };

/**
 * Primary Host invocation shape. Returns the **decoded** payload (never a transport
 * envelope). Request/response are derived from the catalog entry for `C`.
 */
export type TypedInvoker = <C extends HostCommandName>(
  command: C,
  args?: HostCommandRequest<C>,
) => Promise<HostCommandResponse<C>>;

/**
 * Transport-level invoke implemented by adapters (HostProcess, Electron preload):
 * the wire only knows string names and JSON. It is assignable to {@link TypedInvoker};
 * Application code never consumes it directly.
 */
export type WireInvoke = <T>(command: string, args?: object) => Promise<T>;
