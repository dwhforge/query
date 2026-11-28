/**
 * Rust Host child-process lifecycle + framed JSON RPC (ADR-0055 / ADR-0056).
 * No business workflows. Single-owner; start() is not re-entrant.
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
  /** Request/readiness timeout in ms. Defaults to DWHQ_HOST_TIMEOUT_MS or 120_000. */
  timeoutMs?: number;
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
/** Soft cap on buffered unread bytes before rejecting (avoid unbounded growth). */
const MAX_BUFFER = MAX_FRAME + 4;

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
        this.phase = "ready";
      },
      (error) => {
        this.cleanupAfterFailure();
        throw error;
      },
    );
    return this.startPromise;
  }

  private async startInner(): Promise<void> {
    const binary = this.options.hostBin ? resolve(this.options.hostBin) : discoverHostBin(this.options.searchFrom);
    const timeout = this.options.timeoutMs ?? (Number(process.env.DWHQ_HOST_TIMEOUT_MS) || DEFAULT_TIMEOUT);
    const child = spawn(binary, [], {
      stdio: ["pipe", "pipe", "pipe"],
      env: this.options.env ?? process.env,
    });
    this.child = child;
    child.stderr.on("data", () => {});
    let ready = "";
    let address: { path?: string; port?: number };
    try {
      address = await new Promise<{ path?: string; port?: number }>((ok, fail) => {
        let settled = false;
        const done = (err?: Error, addr?: { path?: string; port?: number }) => {
          if (settled) return;
          settled = true;
          clearTimeout(timer);
          child.stdout.off("data", data);
          child.off("error", error);
          child.off("exit", exit);
          if (err) fail(err);
          else ok(addr!);
        };
        const error = (err: Error) => done(err);
        const exit = (code: number | null) =>
          done(new HostTransportError(`dwh-host exited before ready (code ${code})`));
        const data = (chunk: Buffer) => {
          ready += chunk.toString("utf8");
          const unix = ready.match(/DWH_HOST_READY\s+unix\s+(\S+)/);
          const tcp = ready.match(/DWH_HOST_READY\s+tcp\s+(\d+)/);
          if (unix) done(undefined, { path: unix[1] });
          else if (tcp) done(undefined, { port: Number(tcp[1]) });
          else if (ready.length > 8192) ready = ready.slice(-2048);
        };
        const timer = setTimeout(
          () => done(new HostTransportError("dwh-host readiness timeout")),
          timeout,
        );
        child.stdout.on("data", data);
        child.once("error", error);
        child.once("exit", exit);
      });
    } catch (error) {
      this.cleanupAfterFailure();
      throw error;
    }
    const socket = address.path ? connect(address.path) : connect({ host: "127.0.0.1", port: address.port! });
    this.socket = socket;
    try {
      await once(socket, "connect");
    } catch (error) {
      this.cleanupAfterFailure();
      throw error;
    }
    socket.on("data", (chunk) => this.onData(chunk));
    socket.on("error", (error) => this.rejectAll(error instanceof Error ? error : new Error(String(error))));
    socket.on("close", () => this.rejectAll(new HostTransportError("dwh-host socket closed")));
  }

  private cleanupAfterFailure(): void {
    this.phase = "closed";
    this.startPromise = null;
    try {
      this.socket?.destroy();
    } catch {
      /* ignore */
    }
    this.socket = null;
    try {
      this.child?.kill();
    } catch {
      /* ignore */
    }
    this.child = null;
    this.rejectAll(new HostTransportError("Host startup failed"));
    this.buffer = Buffer.alloc(0);
  }

  private rejectAll(error: Error): void {
    for (const pending of this.waiting.values()) pending.reject(error);
    this.waiting.clear();
  }

  private onData(chunk: Buffer): void {
    // Prefer concat only when needed; keep a single growing buffer with size guard.
    this.buffer = this.buffer.length === 0 ? Buffer.from(chunk) : Buffer.concat([this.buffer, chunk]);
    if (this.buffer.length > MAX_BUFFER) {
      this.rejectAll(new HostTransportError("Host receive buffer exceeded limit"));
      this.close();
      return;
    }
    while (this.buffer.length >= 4) {
      const size = this.buffer.readUInt32LE(0);
      if (size > MAX_FRAME) {
        this.rejectAll(new HostTransportError("Host returned oversized frame"));
        this.close();
        return;
      }
      if (this.buffer.length < size + 4) break;
      const frame = this.buffer.subarray(4, size + 4);
      this.buffer = this.buffer.subarray(size + 4);
      let reply: Reply;
      try {
        reply = JSON.parse(frame.toString("utf8")) as Reply;
      } catch {
        this.rejectAll(new HostTransportError("Invalid host response JSON"));
        this.close();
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
    const timeout = this.options.timeoutMs ?? (Number(process.env.DWHQ_HOST_TIMEOUT_MS) || DEFAULT_TIMEOUT);
    return new Promise<T>((resolve, reject) => {
      const timer = setTimeout(() => {
        this.waiting.delete(id);
        reject(new HostTransportError(`${cmd} timed out`));
        this.close();
      }, timeout);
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
        const pending = this.waiting.get(id);
        if (pending) {
          this.waiting.delete(id);
          pending.reject(error);
        }
      });
    });
  }

  /** HostClient-compatible invoke. */
  invoke<T>(command: string, args?: Record<string, unknown>): Promise<T> {
    return this.call<T>(command, args ?? {});
  }

  /** Idempotent shutdown: rejects pendings, destroys socket, kills child. */
  close(): void {
    if (this.phase === "closed" && !this.child && !this.socket) return;
    this.phase = "closed";
    this.startPromise = null;
    try {
      this.socket?.destroy();
    } catch {
      /* ignore */
    }
    this.socket = null;
    this.rejectAll(new HostTransportError("Host closed"));
    try {
      this.child?.kill();
    } catch {
      /* restricted environments may deny kill */
    }
    this.child = null;
    this.buffer = Buffer.alloc(0);
  }
}

/** @deprecated Use HostProcess — retained name for CLI migration shims. */
export { HostProcess as LocalHost };
