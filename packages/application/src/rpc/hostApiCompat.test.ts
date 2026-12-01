import assert from "node:assert/strict";
import {
  HOST_API_FINGERPRINT,
  HOST_RPC_PROTOCOL_VERSION,
  PROJECT_FORMAT_VERSION,
  type HostApiInfo,
} from "@dwhforge/contracts";
import type { HostClient } from "../ports/hostClient";
import { assertHostApiCompatible, checkHostApiCompat, HostApiMismatchError } from "./hostApiCompat";

const good: HostApiInfo = {
  rpcProtocolVersion: HOST_RPC_PROTOCOL_VERSION,
  apiFingerprint: HOST_API_FINGERPRINT,
  projectFormatVersion: PROJECT_FORMAT_VERSION,
  commands: ["host_api_info", "query_edit"],
};
const hostReturning = (info: HostApiInfo): HostClient & { calls: string[] } => {
  const calls: string[] = [];
  return { calls, invoke: (async (command: string) => { calls.push(command); return info; }) as unknown as HostClient["invoke"] };
};

{
  const host = hostReturning(good);
  assert.deepEqual(await checkHostApiCompat(host), good);
  assert.deepEqual(host.calls, ["host_api_info"], "exactly one handshake request");
}
for (const [patch, reason] of [
  [{ apiFingerprint: "hcf_0000000000000000" }, "fingerprint"],
  [{ rpcProtocolVersion: HOST_RPC_PROTOCOL_VERSION + 1 }, "rpc_protocol"],
  [{ projectFormatVersion: PROJECT_FORMAT_VERSION + 1 }, "project_format"],
] as const) {
  const bad = { ...good, ...patch };
  await assert.rejects(checkHostApiCompat(hostReturning(bad)),
    (e: unknown) => e instanceof HostApiMismatchError && e.reason === reason);
  assert.throws(() => assertHostApiCompatible(bad), HostApiMismatchError);
}
console.log("ok hostApiCompat.test.ts");
