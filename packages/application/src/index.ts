/** @dwhforge/application — deliberate public surface (ADR-0055). */
export type { HostClient } from "./ports/hostClient";

// Query Editing lands in ./queries once the dependency cluster (pipeline types,
// joinKeys, mappingCreate helpers) is moved. Until then, hosts continue to use
// @dwhforge/app shims that will re-export from here.
