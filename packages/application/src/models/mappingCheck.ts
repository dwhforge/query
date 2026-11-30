/** Durable mapping quality check IR (ADR-0027 / ADR-0029). */

export type {
  CheckAggregateCell,
  CheckComparability,
  CheckDeltaAttribution,
  CheckInputRevision,
  CheckRun,
  MappingAllowDecision,
  MappingCheck,
  MappingCheckProjection,
} from "@dwhforge/contracts";

/** Rust-generated frozen remap preview (held until confirm; not persisted on Project). */
export type { FrozenRemapPreview, FrozenRemapChange } from "@dwhforge/contracts";
