import assert from "node:assert/strict";
import { mkdtempSync, writeFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { HostProcess } from "./hostProcess";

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
  socket.on('data', chunk => {
   input = Buffer.concat([input, chunk]);
   while (input.length >= 4 && input.length >= input.readUInt32LE(0) + 4) {
    const size = input.readUInt32LE(0);
    const req = JSON.parse(input.subarray(4, size + 4));
    input = input.subarray(size + 4);
    if (req.cmd === 'exit') process.exit(0);
    if (req.cmd === 'wait') continue;
    const body = Buffer.from(JSON.stringify(req.cmd === 'invalid' ? null : { id: req.id, ok: true, result: req.args }));
    const header = Buffer.alloc(4); header.writeUInt32LE(body.length);
    socket.write(Buffer.concat([header, body]));
   }
  });
 });
 server.listen(0, '127.0.0.1', () => {
  const line = 'DWH_HOST_READY tcp ' + server.address().port + '\\n';
  process.stdout.write(line.slice(0, -3));
  setTimeout(() => process.stdout.write(line.slice(-3)), 30);
 });
}
`, { mode: 0o755 });
  const hosts: HostProcess[] = [];
  function host(wait = false, timeoutMs = 2000) {
    const h = new HostProcess({ hostBin: bin, timeoutMs, env: { ...process.env, FAKE_HOST_WAIT: wait ? "1" : "" } });
    hosts.push(h);
    return h;
  }
  try {
    const normal = host();
    await Promise.all([normal.start(), normal.start()]);
    assert.equal(normal.lifecycle, "ready");
    assert.deepEqual(await normal.call("echo", { ok: false, data: 42 }), { ok: false, data: 42 });
    assert.deepEqual(await Promise.all([normal.call("echo", 1), normal.call("echo", 2)]), [1, 2]);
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
