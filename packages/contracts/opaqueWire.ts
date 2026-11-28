/**
 * Opaque wire placeholders for payloads not yet fully exported from Rust (ADR-0029 / ADR-0055).
 * Contracts must not import @dwhforge/application or UI. Application owns rich models and casts at the boundary.
 */
export type WireProject = unknown;
export type WireKeyMapDef = unknown;
export type WireKeyMapEntry = unknown;
export type WireKeyMapDirtyDelta = unknown;
export type WirePgImportRegistry = unknown;
