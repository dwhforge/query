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

/**
 * Typed path: a structured `errorDetail` is authoritative — only its `kind` is consulted
 * (ADR-0029). The message regexes below exist for **untyped legacy** Host failures
 * (`RpcError::Message`, still emitted by commands not yet migrated to `HostError`) and
 * for non-Host errors such as aborted fetches. Tracked in the exception register
 * (docs/plans/zero-manual-domain-mapping-audit.md, "Untyped Host error fallbacks");
 * delete when no Host command returns a bare string error.
 */
const LEGACY_CANCELLED_MESSAGE = /preview cancelled|superseded|cancelled/i;
const LEGACY_CONFLICT_MESSAGE = /refused|hash mismatch|conflict|concurrently/i;

function kindOf(e: unknown): HostError["kind"] | null {
  return e instanceof HostRpcError ? e.kind : null;
}
function messageOf(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

export function isHostCancelled(e: unknown): boolean {
  const kind = kindOf(e);
  if (kind !== null) return kind === "cancelled";
  return LEGACY_CANCELLED_MESSAGE.test(messageOf(e));
}

/** `Conflict` is also the documented mapping for stale-revision transport failures. */
export function isHostConflict(e: unknown): boolean {
  const kind = kindOf(e);
  if (kind !== null) return kind === "conflict";
  return LEGACY_CONFLICT_MESSAGE.test(messageOf(e));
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
