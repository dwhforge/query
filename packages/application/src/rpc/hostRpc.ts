/**
 * Structured host IPC errors (ADR-0029).
 * Main resolves an ok/false envelope so `errorDetail` survives Electron handle.
 */
import type { HostError } from "@dwhforge/contracts";
import { isAbortError } from "../matching/abortable";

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

/**
 * Classification uses **only** the structured `errorDetail.kind` (ADR-0029 / ADR-0056).
 * Every Host dispatch failure carries a `HostError` (Rust `RpcError` has no kind-less form;
 * X-025 closed), so Host message text is never inspected. A client-side `AbortError`
 * (our own AbortSignal) is the only non-Host cancellation. Transport disconnect/timeout
 * errors are Application-level and are neither cancelled nor conflict.
 */
function kindOf(e: unknown): HostError["kind"] | null {
  return e instanceof HostRpcError ? e.kind : null;
}

export function isHostCancelled(e: unknown): boolean {
  return kindOf(e) === "cancelled" || isAbortError(e);
}

/** `Conflict` is also the documented mapping for stale-revision transport failures. */
export function isHostConflict(e: unknown): boolean {
  return kindOf(e) === "conflict";
}

export function isHostNotFound(e: unknown): boolean {
  return kindOf(e) === "not_found";
}

export function isHostPermissionDenied(e: unknown): boolean {
  return kindOf(e) === "permission_denied";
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
  return new HostRpcError(String(e), null);
}

/** Decode the Electron IPC envelope at the desktop adapter, never a domain payload. */
export function unpackInvokeReply<T>(reply: InvokeReply<T>): T {
  if (reply && reply.ok === true && "result" in reply) return reply.result;
  if (reply && reply.ok === false && typeof reply.message === "string") {
    throw new HostRpcError(reply.message, reply.errorDetail ?? reply.error_detail ?? null);
  }
  throw new HostRpcError("Invalid Host IPC reply");
}
