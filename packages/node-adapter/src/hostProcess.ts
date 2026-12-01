/**
 * Rust Host child-process lifecycle + framed JSON RPC (ADR-0055 / ADR-0056).
 * No business workflows. Single-owner; concurrent start() calls share startup.
 *
 * `call` / successful replies return **decoded application payloads** (the
 * Host frame `result`). Transport envelopes are unwrapped here; failures
 * reject with `HostTransportError` (+ optional `errorDetail`). Domain
 * payloads that contain an `ok` field (e.g. parse_export `{ok,log}`) are
 * returned as values — not re-interpreted as envelopes.
 *
 * Lifecycle:
 * - constructed → idle
 * - start() → starting → ready (or failed → closed)
 * - call/invoke while ready
 * - close() / failed start → closed (idempotent); pending requests rejected
 */
import { spawn, type ChildProcessWithoutNullStreams } from "node:child_process";
import { existsSync } from "node:fs";
import { Socket, connect } from "node:net";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { once } from "node:events";
import type { HostError } from "@dwhforge/contracts";

export type HostProcessOptions = {
  /** Absolute path to dwh-host. Defaults to DWHQ_HOST_BIN or discoverable target/release. */
  hostBin?: string;
  /** Request timeout in ms; 0 disables it. Defaults to DWHQ_HOST_TIMEOUT_MS or 120_000. */
  timeoutMs?: number;
  /** Readiness/connect timeout, independent of long-running RPCs. */
  startupTimeoutMs?: number;
  /** Native library / resource working directory. */
  cwd?: string;
  /** Forward Host diagnostics to stderr (never pollute CLI JSON stdout). */
  forwardLogs?: boolean;
  /** Optional working directory hint for discovery (pack root, not source tree). */
  searchFrom?: string;
  env?: NodeJS.ProcessEnv;
};

export class HostTransportError extends Error {
  readonly errorDetail: HostError | null;
  constructor(message: string, errorDetail: HostError | null = null) {
    super(message);
    this.name = "HostTransportError";
    this.errorDetail = errorDetail;
  }
}

type Reply = {
  id?: number;
  ok?: boolean;
  result?: unknown;
  error?: string;
  error_detail?: HostError | null;
};

type Phase = "idle" | "starting" | "ready" | "closed";

const DEFAULT_TIMEOUT = 120_000;
const MAX_FRAME = 64 * 1024 * 1024;

function discoverHostBin(searchFrom?: string): string {
  if (process.env.DWHQ_HOST_BIN) return resolve(process.env.DWHQ_HOST_BIN);
  let dir = searchFrom ? resolve(searchFrom) : dirname(fileURLToPath(import.meta.url));
  for (let i = 0; i < 12; i++) {
    for (const name of ["dwh-host", "dwh-host.exe"]) {
      const candidate = join(dir, "target/release", name);
      if (existsSync(candidate)) return candidate;
      const beside = join(dir, name);
      if (existsSync(beside)) return beside;
    }
    if (existsSync(join(dir, "backend/Cargo.toml")) || existsSync(join(dir, "dist/cli/dwhq.mjs"))) {
      const release = join(dir, "target/release", process.platform === "win32" ? "dwh-host.exe" : "dwh-host");
      return release;
    }
    const parent = dirname(dir);
    if (parent === dir) break;
    dir = parent;
  }
  return resolve(process.cwd(), "target/release", process.platform === "win32" ? "dwh-host.exe" : "dwh-host");
}

function asHostError(detail: unknown): HostError | null {
  if (!detail || typeof detail !== "object") return null;
  const kind = (detail as { kind?: unknown }).kind;
  if (
    kind === "validation" ||
    kind === "conflict" ||
    kind === "not_found" ||
    kind === "permission_denied" ||
    kind === "unsupported" ||
    kind === "cancelled" ||
    kind === "internal"
  ) {
    return detail as HostError;
  }
  return null;
}

/** Local, single-owner DWHQuery Host transport. Does not expose generic RPC as a product command. */
export class HostProcess {
  private child: ChildProcessWithoutNullStreams | null = null;
  private socket: Socket | null = null;
  private waiting = new Map<number, { resolve: (value: unknown) => void; reject: (error: Error) => void }>();
  private buffer = Buffer.alloc(0);
  private nextId = 0;
  private phase: Phase = "idle";
  private startPromise: Promise<void> | null = null;
  private readonly options: HostProcessOptions;
  private readonly shutdown = new AbortController();

  private get timeoutMs(): number {
    return this.options.timeoutMs ?? (Number(process.env.DWHQ_HOST_TIMEOUT_MS) || DEFAULT_TIMEOUT);
  }

  private get startupTimeoutMs(): number {
    return this.options.startupTimeoutMs ?? (this.timeoutMs || DEFAULT_TIMEOUT);
  }

  constructor(options: HostProcessOptions = {}) {
    this.options = options;
  }

  get lifecycle(): Phase {
    return this.phase;
  }

  async start(): Promise<void> {
    if (this.phase === "ready") return;
    if (this.phase === "closed") throw new HostTransportError("HostProcess is closed; create a new instance");
    if (this.startPromise) return this.startPromise;
    this.phase = "starting";
    this.startPromise = this.startInner().then(
      () => {
        if (this.shutdown.signal.aborted) throw this.shutdown.signal.reason;
        this.phase = "ready";
      },
      (error) => {
        this.terminate(error instanceof Error ? error : new HostTransportError(String(error)));
        throw error;
      },
    );
    return this.startPromise;
  }

  private async startInner(): Promise<void> {
    const binary = this.options.hostBin ? resolve(this.options.hostBin) : discoverHostBin(this.options.searchFrom);
    const child = spawn(binary, [], {
      stdio: ["pipe", "pipe", "pipe"],
      env: this.options.env ?? process.env,
      cwd: this.options.cwd,
    });
    this.child = child;
    // Pipe teardown after kill/close can emit libuv codes Node rejects as
    // RangeError ERR_OUT_OF_RANGE (e.g. errno 232). Without listeners those
    // become uncaughtException and Electron shows a modal that bricks E2E.
    const ignorePipeTeardown = (error: Error) => {
      if (this.phase === "closed") return;
      this.terminate(
        error instanceof Error ? error : new HostTransportError(String(error)),
      );
    };
    child.stdout.on("error", ignorePipeTeardown);
    child.stderr.on("error", ignorePipeTeardown);
    if (this.options.forwardLogs) {
      child.stdout.on("data", chunk => process.stderr.write(chunk));
      child.stderr.on("data", chunk => process.stderr.write(chunk));
    } else {
      child.stderr.resume();
    }
    child.stdout.setEncoding("utf8");
    child.on("error", error => this.terminate(error));
    child.on("exit", code => this.terminate(new HostTransportError(`dwh-host exited (code ${code})`)));
    const signal = this.shutdown.signal;
    let ready = "";
    const address = await new Promise<{ path?: string; port?: number }>((ok, fail) => {
      const cleanup = () => {
        clearTimeout(timer);
        child.stdout.off("data", data);
        signal.removeEventListener("abort", abort);
      };
      const abort = () => { cleanup(); fail(signal.reason); };
      const data = (chunk: string) => {
        ready += chunk;
        // A chunk boundary is not a complete readiness line.
        const match = ready.match(/DWH_HOST_READY[ \t]+(unix|tcp)[ \t]+([^\r\n]+)\r?\n/);
        if (!match) {
          if (ready.length > 8192) ready = ready.slice(-2048);
          return;
        }
        cleanup();
        ok(match[1] === "unix" ? { path: match[2] } : { port: Number(match[2]) });
      };
      const timer = setTimeout(() => this.terminate(new HostTransportError("dwh-host readiness timeout")), this.startupTimeoutMs);
      signal.addEventListener("abort", abort, { once: true });
      child.stdout.on("data", data);
    });
    signal.throwIfAborted();
    child.stdout.resume();
    const socket = address.path ? connect(address.path) : connect({ host: "127.0.0.1", port: address.port! });
    this.socket = socket;
    socket.setNoDelay(true);
    socket.on("data", (chunk: Buffer) => this.onData(chunk));
    socket.on("error", error => this.terminate(error));
    socket.on("close", () => this.terminate(new HostTransportError("dwh-host socket closed")));
    await once(socket, "connect", { signal: AbortSignal.any([signal, AbortSignal.timeout(this.startupTimeoutMs)]) });
  }

  private terminate(error: Error): void {
    if (this.phase === "closed") return;
    this.phase = "closed";
    this.shutdown.abort(error);
    this.startPromise = null;
    const { socket, child } = this;
    this.socket = null;
    this.child = null;
    socket?.destroy();
    // Drop stdio before kill so destroy/EPIPE races stay on handled streams.
    try { child?.stdout?.destroy(); } catch { /* ignore */ }
    try { child?.stderr?.destroy(); } catch { /* ignore */ }
    try { child?.stdin?.destroy(); } catch { /* ignore */ }
    try { child?.kill(); } catch { /* restricted environments may deny kill */ }
    for (const pending of this.waiting.values()) pending.reject(error);
    this.waiting.clear();
    this.buffer = Buffer.alloc(0);
  }

  private onData(chunk: Buffer): void {
    // Prefer concat only when needed; keep a single growing buffer with size guard.
    this.buffer = this.buffer.length === 0 ? Buffer.from(chunk) : Buffer.concat([this.buffer, chunk]);
    while (this.buffer.length >= 4) {
      const size = this.buffer.readUInt32LE(0);
      if (size > MAX_FRAME) {
        this.terminate(new HostTransportError("Host returned oversized frame"));
        return;
      }
      if (this.buffer.length < size + 4) break;
      const frame = this.buffer.subarray(4, size + 4);
      this.buffer = this.buffer.subarray(size + 4);
      let reply: Reply;
      try {
        reply = JSON.parse(frame.toString("utf8")) as Reply;
        if (!reply || typeof reply !== "object" || typeof reply.ok !== "boolean") throw new Error("Invalid envelope");
      } catch {
        this.terminate(new HostTransportError("Invalid host response JSON"));
        return;
      }
      const pending = this.waiting.get(reply.id ?? -1);
      if (!pending) continue;
      this.waiting.delete(reply.id!);
      if (reply.ok === true) pending.resolve(reply.result);
      else {
        pending.reject(
          new HostTransportError(reply.error || "Host request failed", asHostError(reply.error_detail)),
        );
      }
    }
  }

  async call<T>(cmd: string, args: unknown): Promise<T> {
    if (this.phase !== "ready" || !this.socket || this.socket.destroyed) {
      throw new HostTransportError("Host is not connected");
    }
    const id = ++this.nextId;
    const encoded = Buffer.from(JSON.stringify({ id, cmd, args }), "utf8");
    if (encoded.length > MAX_FRAME) throw new HostTransportError("Host request exceeds 64 MiB");
    const frame = Buffer.allocUnsafe(4 + encoded.length);
    frame.writeUInt32LE(encoded.length, 0);
    encoded.copy(frame, 4);
    return new Promise<T>((resolve, reject) => {
      const timer = this.timeoutMs > 0 ? setTimeout(() => {
        this.terminate(new HostTransportError(`${cmd} timed out`));
      }, this.timeoutMs) : undefined;
      this.waiting.set(id, {
        resolve: (value) => {
          clearTimeout(timer);
          resolve(value as T);
        },
        reject: (error) => {
          clearTimeout(timer);
          reject(error);
        },
      });
      this.socket!.write(frame, (error) => {
        if (!error) return;
        this.terminate(error);
      });
    });
  }

  /** HostClient-compatible invoke. */
  invoke<T>(command: string, args?: object): Promise<T> {
    return this.call<T>(command, args ?? {});
  }

  /** Idempotent shutdown: rejects pendings, destroys socket, kills child. */
  close(): void {
    this.terminate(new HostTransportError("Host closed"));
  }
}
