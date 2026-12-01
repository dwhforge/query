import { test } from "node:test";
import assert from "node:assert/strict";
import { invokeHost } from "../../hosts/desktop/electron/hostIpc.mjs";

test("IPC wraps decoded domain result exactly once", async () => {
  const value = { ok: false, result: { rows: [] } };
  const args = { queryId: "q" };
  const host = { async invoke(command, actualArgs) {
    assert.equal(command, "preview");
    assert.equal(actualArgs, args);
    return value;
  } };
  assert.deepEqual(await invokeHost(host, "preview", args), { ok: true, result: value });
});

test("IPC preserves structured Host errors and normalizes transport failures", async () => {
  const errorDetail = { kind: "conflict", message: "changed" };
  const error = Object.assign(new Error("write refused"), { errorDetail });
  const host = { async invoke() { throw error; } };
  assert.deepEqual(await invokeHost(host, "save", {}), { ok: false, message: "write refused", errorDetail });
  assert.deepEqual(await invokeHost(null, "save", {}), { ok: false, message: "dwh-host is not running", errorDetail: null });
});
