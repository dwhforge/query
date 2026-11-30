/**
 * Host API compatibility handshake (ADR-0029 / ADR-0056).
 *
 * The Rust command catalog yields `HOST_API_FINGERPRINT` at generation time and the
 * running Host reports its own via `host_api_info`. A mismatch means the generated
 * TypeScript contracts and the Host binary were built from different catalogs, so
 * typed requests/responses cannot be trusted — refuse instead of guessing.
 */
import {
  HOST_API_FINGERPRINT,
  HOST_RPC_PROTOCOL_VERSION,
  PROJECT_FORMAT_VERSION,
} from "@dwhforge/contracts";
import type { HostApiInfo } from "@dwhforge/contracts";
import type { HostClient } from "../ports/hostClient";
import { createInvoker } from "./createInvoker";

export class HostApiMismatchError extends Error {
  readonly reason: "fingerprint" | "rpc_protocol" | "project_format";
  readonly expected: string | number;
  readonly actual: string | number;
  constructor(
    reason: HostApiMismatchError["reason"],
    expected: string | number,
    actual: string | number,
  ) {
    super(
      `Host API mismatch (${reason}): client expects ${expected}, Host reports ${actual}. ` +
        "Rebuild the Host and regenerate contracts (npm run types:generate).",
    );
    this.name = "HostApiMismatchError";
    this.reason = reason;
    this.expected = expected;
    this.actual = actual;
  }
}

/** Pure check of a Host report against this build's generated contracts. */
export function assertHostApiCompatible(info: HostApiInfo): HostApiInfo {
  if (info.apiFingerprint !== HOST_API_FINGERPRINT) {
    throw new HostApiMismatchError("fingerprint", HOST_API_FINGERPRINT, info.apiFingerprint);
  }
  if (info.rpcProtocolVersion !== HOST_RPC_PROTOCOL_VERSION) {
    throw new HostApiMismatchError("rpc_protocol", HOST_RPC_PROTOCOL_VERSION, info.rpcProtocolVersion);
  }
  if (info.projectFormatVersion !== PROJECT_FORMAT_VERSION) {
    throw new HostApiMismatchError("project_format", PROJECT_FORMAT_VERSION, info.projectFormatVersion);
  }
  return info;
}

/** Ask the Host for `host_api_info` and refuse a mismatched catalog. */
export async function checkHostApiCompat(host: HostClient): Promise<HostApiInfo> {
  const info = await createInvoker(host)("host_api_info", {});
  return assertHostApiCompatible(info);
}
