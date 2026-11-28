/**
 * Structured host IPC errors (ADR-0029).
 * Main resolves an ok/false envelope so `errorDetail` survives Electron handle.
 */
import type { HostError } from "@dwhforge/contracts";

export class HostRpcError extends Error {
  readonly errorDetail: HostError | null;

  constructor(message: string, errorDetail: HostError | null = null) {
    super(message);
    this.name = "HostRpcError";
    this.errorDetail = errorDetail;
  }

  get kind(): HostError["kind"] | null {
    return this.errorDetail?.kind ?? null;
  }
}

/** IPC reply envelope (must be `resolve`, never `reject`, from Electron main). */
export type InvokeReply<T> =
  | { ok: true; result: T }
  | {
      ok: false;
      message: string;
      errorDetail?: HostError | null;
      error_detail?: HostError | null;
    };

export function isHostRpcError(e: unknown): e is HostRpcError {
  return e instanceof HostRpcError;
}

export function isHostCancelled(e: unknown): boolean {
  if (e instanceof HostRpcError && e.kind === "cancelled") return true;
  const msg = e instanceof Error ? e.message : String(e);
  // Also match `String(err)` forms ("Error: Preview superseded.") and bare banners.
  if (/preview cancelled|superseded|cancelled/i.test(msg)) return true;
  if (e instanceof Error && /preview cancelled|superseded|cancelled/i.test(String(e))) {
    return true;
  }
  return false;
}

export function isHostConflict(e: unknown): boolean {
  if (e instanceof HostRpcError && e.kind === "conflict") return true;
  const msg = e instanceof Error ? e.message : String(e);
  return /refused|hash mismatch|conflict|concurrently/i.test(msg);
}

/** Normalize Electron / host reject payloads into HostRpcError. */
export function normalizeHostReject(e: unknown): HostRpcError {
  if (e instanceof HostRpcError) return e;
  if (e && typeof e === "object" && "message" in e) {
    const rec = e as {
      message?: unknown;
      errorDetail?: HostError | null;
      error_detail?: HostError | null;
    };
    const message =
      typeof rec.message === "string" ? rec.message : String(rec.message ?? e);
    const detail = rec.errorDetail ?? rec.error_detail ?? null;
    return new HostRpcError(message, detail);
  }
  if (e instanceof Error) return new HostRpcError(e.message, null);
  return new HostRpcError(String(e), null);
}

/**
 * True when `reply` is an ADR-0029 transport envelope, not a domain payload.
 *
 * Domain results may contain an `ok` field (e.g. `{ ok, log }` from parse/build
 * export). Those are NOT envelopes: envelopes always carry `result` on success
 * or `message` / `errorDetail` / `error_detail` on failure (ADR-0056).
 */
export function isTransportEnvelope(reply: unknown): reply is InvokeReply<unknown> {
  if (!reply || typeof reply !== "object") return false;
  const rec = reply as Record<string, unknown>;
  if (typeof rec.ok !== "boolean") return false;
  if (rec.ok === true) return "result" in rec;
  return "message" in rec || "errorDetail" in rec || "error_detail" in rec;
}

/**
 * Unpack an ADR-0029 transport envelope.
 * For **adapters only** (Electron platform → HostClient). Application
 * `createInvoker` assumes the client already returns decoded payloads.
 * Domain payloads that happen to include `ok` must pass through unchanged.
 */
export function unpackInvokeReply<T>(reply: InvokeReply<T> | T): T {
  if (!isTransportEnvelope(reply)) return reply as T;
  if (reply.ok) return reply.result as T;
  throw normalizeHostReject({
    message: reply.message,
    errorDetail: reply.errorDetail ?? reply.error_detail ?? null,
  });
}
