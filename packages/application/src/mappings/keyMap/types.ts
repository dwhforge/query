import type { KeyMapDirtyDelta } from "../dirtyDelta";
import type { KeyMapJoinCtx } from "@dwhforge/contracts";
import type { KeyMapDef } from "../../models/pipeline";

/** Join identity + probe context — Rust-generated contract (ADR-0056). */
export type { KeyMapJoinCtx };

export type KeyMapTabSession = {
  map: KeyMapDef;
  /** Optimistic concurrency token from last warehouse read (source storage). */
  contentHash?: string;
  /** ADR-0022 dirty delta for source Save. */
  dirtyDelta?: KeyMapDirtyDelta | null;
  /**
   * Unsaved editor edits (seed/ref included). Set when the editor changes rows
   * or reports a non-empty dirtyDelta; cleared on rebind / successful settle.
   * Merge must not overwrite divergent rows while this is true — even if
   * `dirtyDelta` is null (seed/ref have no warehouse dirty wire).
   */
  localDraft?: boolean;
  /** Editor store Save API — one in-flight capture; confirm/abort take its token. */
  saveApi?: {
    captureSave: () => {
      token: number;
      delta: KeyMapDirtyDelta | null;
    } | null;
    confirmSave: (token: number) => void;
    abortSave: (token: number) => void;
    isSaving: () => boolean;
  };
  /** True while a warehouse write for this tab is awaiting a response. */
  saveInFlight?: boolean;
  /** Bumped after successful WH Save when editor saveApi is absent. */
  dirtyResetSeq?: number;
  totalCount?: number | null;
  pickTo?: string[];
  suggestedFrom?: string[];
  suggestedFromParts?: string[][];
  joinCtx?: KeyMapJoinCtx;
};
