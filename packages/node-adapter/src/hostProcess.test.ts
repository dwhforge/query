import assert from "node:assert/strict";
import { mkdtempSync, writeFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { HostProcess, HostTransportError, type HostProcessOptions } from "./hostProcess";

// Exercise the real process/socket boundary, without requiring a Rust build.
if (process.platform !== "win32") {
  const dir = mkdtempSync(join(tmpdir(), "dwh-host-test-"));
  const bin = join(dir, "fake-host");
  writeFileSync(bin, `#!${process.execPath}
const net = require('node:net');
if (process.env.FAKE_HOST_WAIT) { setInterval(() => {}, 1000); }
else {
 const server = net.createServer(socket => {
  let input = Buffer.alloc(0);
  let delayed;
  const send = reply => {
    const body = Buffer.from(JSON.stringify(reply));
    const header = Buffer.alloc(4); header.writeUInt32LE(body.length);
    socket.write(Buffer.concat([header, body]));
  };
  socket.on('data', chunk => {
   input = Buffer.concat([input, chunk]);
   while (input.length >= 4 && input.length >= input.readUInt32LE(0) + 4) {
    const size = input.readUInt32LE(0);
    const req = JSON.parse(input.subarray(4, size + 4));
    input = input.subarray(size + 4);
    if (req.cmd === 'exit') process.exit(0);
    if (req.cmd === 'wait') continue;
    if (req.cmd === 'preview_workspace') { delayed = req.id; continue; }
    if (req.cmd === 'cancel_running_query') {
      send({id: req.id, ok: true, result: true});
      send({id: delayed, ok: false, error: 'preview cancelled', error_detail: {kind: 'cancelled', message: 'preview cancelled'}});
      continue;
    }
    const reply = req.cmd === 'invalid' ? null : req.cmd === 'conflict'
      ? { id: req.id, ok: false, error: 'write refused', error_detail: {kind: 'conflict', message: 'changed'} }
      : { id: req.id, ok: true, result: req.cmd === 'context' ? {cwd: process.cwd(), fixture: process.env.DWH_FIXTURES_DIR} : req.args };
    send(reply);
   }
  });
 });
 const announce = () => {
  const address = server.address();
  const line = Buffer.from('DWH_HOST_READY ' + (typeof address === 'string' ? 'unix ' + address : 'tcp ' + address.port) + '\\n');
  const split = process.env.FAKE_HOST_SOCKET ? line.indexOf(Buffer.from('é')) + 1 : line.length - 3;
  process.stdout.write(line.subarray(0, split));
  setTimeout(() => process.stdout.write(line.subarray(split)), 30);
 };
 if (process.env.FAKE_HOST_SOCKET) server.listen(process.env.FAKE_HOST_SOCKET, announce);
 else server.listen(0, '127.0.0.1', announce);
}
`, { mode: 0o755 });
  const hosts: HostProcess[] = [];
  function host(wait = false, timeoutMs = 2000, options: HostProcessOptions = {}) {
    const h = new HostProcess({ hostBin: bin, timeoutMs, env: { ...process.env, FAKE_HOST_WAIT: wait ? "1" : "" }, ...options });
    hosts.push(h);
    return h;
  }
  try {
    const normal = host();
    await Promise.all([normal.start(), normal.start()]);
    assert.equal(normal.lifecycle, "ready");
    assert.deepEqual(await normal.call("echo", { ok: false, data: 42 }), { ok: false, data: 42 });
    assert.deepEqual(await Promise.all([normal.call("echo", 1), normal.call("echo", 2)]), [1, 2]);
    await assert.rejects(normal.call("conflict", {}), (error: unknown) =>
      error instanceof HostTransportError && error.errorDetail?.kind === "conflict");
    assert.equal(normal.lifecycle, "ready", "domain refusal must not close transport");
    const preview = normal.invoke("preview_workspace", {});
    const cancelledPreview = assert.rejects(preview, (error: unknown) =>
      error instanceof HostTransportError && error.errorDetail?.kind === "cancelled");
    assert.equal(await normal.invoke("cancel_running_query", {}), true);
    await cancelledPreview;
    assert.equal(normal.lifecycle, "ready");
    assert.deepEqual(await normal.invoke("echo", { afterCancel: true }), { afterCancel: true });
    await assert.rejects(normal.call("exit", {}));
    assert.equal(normal.lifecycle, "closed");
    await assert.rejects(normal.start());

    const cancelled = host(true);
    const starting = cancelled.start();
    cancelled.close();
    await assert.rejects(starting, /Host closed/);
    assert.equal(cancelled.lifecycle, "closed");

    const late = host(true, 50);
    await assert.rejects(late.start(), /readiness timeout/);
    assert.equal(late.lifecycle, "closed");

    const invalid = host();
    await invalid.start();
    await assert.rejects(invalid.call("invalid", {}), /Invalid host response/);
    assert.equal(invalid.lifecycle, "closed");

    // Desktop uses a finite startup bound but allows long-running operations.
    const desktop = host(false, 0, { startupTimeoutMs: 2000, cwd: dir,
      env: { ...process.env, FAKE_HOST_WAIT: "", DWH_FIXTURES_DIR: join(dir, "fixtures") } });
    await desktop.start();
    assert.deepEqual(await desktop.call("context", {}), { cwd: dir, fixture: join(dir, "fixtures") });
    const longRequest = desktop.call("wait", {});
    const pendingState = await Promise.race([longRequest.then(() => "resolved", () => "rejected"),
      new Promise(resolve => setTimeout(() => resolve("pending"), 50))]);
    assert.equal(pendingState, "pending");
    desktop.close();
    await assert.rejects(longRequest, /Host closed/);

    const unix = host(false, 2000, { env: { ...process.env, FAKE_HOST_WAIT: "", FAKE_HOST_SOCKET: join(dir, "é socket") } });
    await unix.start();
    assert.deepEqual(await unix.call("echo", { unix: true }), { unix: true });
    unix.close();

    const desktopStartup = host(true, 0, { startupTimeoutMs: 50 });
    await assert.rejects(desktopStartup.start(), /readiness timeout/);

    const timed = host(false, 1000);
    await timed.start();
    await assert.rejects(timed.call("wait", {}), /timed out/);
    assert.equal(timed.lifecycle, "closed");

    const waiting = host();
    await waiting.start();
    const pending = waiting.call("wait", {});
    waiting.close();
    await assert.rejects(pending, /Host closed/);
  } finally {
    hosts.forEach(h => h.close());
    rmSync(dir, { recursive: true, force: true });
  }
  console.log("HostProcess lifecycle and framing ok");
}
