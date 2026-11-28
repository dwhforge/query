/** Shim → @dwhforge/application (ADR-0055). */
export {
  HostRpcError,
  unpackInvokeReply,
  normalizeHostReject,
  isHostRpcError,
  isHostCancelled,
  isHostConflict,
  type InvokeReply,
} from "@dwhforge/application";
