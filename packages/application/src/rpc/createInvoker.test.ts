/**
 * createInvoker assumes HostClient returns decoded payloads (ADR-0056).
 * Domain results with an `ok` field must not be treated as envelopes.
 */
import { createInvoker } from "./createInvoker";
import type { HostClient } from "../ports/hostClient";
import { HostRpcError, isHostCancelled } from "./hostRpc";

function assert(cond: unknown, msg: string): asserts cond {
  if (!cond) throw new Error(msg);
}

class FakeDecodedHost implements HostClient {
  constructor(
    private readonly handler: (
      command: string,
      args?: Record<string, unknown>,
    ) => unknown | Promise<unknown>,
  ) {}

  invoke = (async (command: string, args?: Record<string, unknown>) =>
    this.handler(command, args)) as unknown as HostClient["invoke"];
}

{
  const host = new FakeDecodedHost((command) => {
    if (command === "parse_export") return { ok: false, log: "dbt failed" };
    if (command === "build_export") return { ok: true, log: "ok" };
    throw new Error(`unexpected ${command}`);
  });
  const invoke = createInvoker(host);
  const fail = (await invoke("parse_export", {})) as { ok: boolean; log: string };
  assert(fail.ok === false && fail.log === "dbt failed", "parse_export domain ok:false");
  const ok = (await invoke("build_export", {})) as { ok: boolean; log: string };
  assert(ok.ok === true && ok.log === "ok", "build_export domain ok:true");
}

{
  const host = new FakeDecodedHost(() => {
    throw {
      message: "Preview superseded.",
      errorDetail: { kind: "cancelled", message: "Preview superseded." },
    };
  });
  const invoke = createInvoker(host);
  let caught: unknown;
  try {
    await invoke("preview_workspace", {});
  } catch (e) {
    caught = e;
  }
  assert(caught instanceof HostRpcError, "normalized HostRpcError");
  assert(isHostCancelled(caught), "cancelled kind");
}

{
  // Dual clients: decoded payloads stay isolated (no envelope re-unpack).
  const a = createInvoker(
    new FakeDecodedHost(() => ({ ok: false, log: "A" })),
  );
  const b = createInvoker(
    new FakeDecodedHost(() => ({ ok: true, log: "B" })),
  );
  const ra = (await a("parse_export")) as { ok: boolean; log: string };
  const rb = (await b("parse_export")) as { ok: boolean; log: string };
  assert(ra.log === "A" && rb.log === "B", "dual decoded clients");
}

console.log("ok createInvoker.test.ts");
