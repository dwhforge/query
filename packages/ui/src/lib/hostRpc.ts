/** Shim → @dwhforge/application (ADR-0055 / ADR-0056). */
export {
  HostRpcError,
  unpackInvokeReply,
  isTransportEnvelope,
  normalizeHostReject,
  isHostRpcError,
  isHostCancelled,
  isHostConflict,
  type InvokeReply,
} from "@dwhforge/application";
