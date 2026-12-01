# Phase 1c – Graph Authority migration (increment)

The Rust `dwh-pipeline::graph_authoring` module is the canonical *read-only*
authoring projection. It tolerates unknown and external dependencies and cycles.
Compilation remains strict via existing `graph::topo_queries_from`.

`graph_project` is one lock-free RPC returning graph edges, unresolved identifiers,
and requested reverse closures in a single result (no all-pairs expansion). The Application SDK port does not
reimplement graph semantics and can be called by Desktop and CLI adapters.

## Not yet switched

(Historical — superseded by "Cutover complete" below.) The first slice left
synchronous consumers on `graphDeps.ts`; it is now deleted.

## Verification

`cargo test -p dwh-pipeline` in `backend`, application typecheck and Desktop/CLI
smoke tests are required. The read-only endpoint does not perform edits.

## Additional batch scope (forward + reverse)

`graph_project` accepts `upstreamRoots` as well as `reverseRoots` in one Host call.
The authoring projection includes unresolved references rather than claiming a
compilable complete graph. Missing closure keys are an explicit error in the
Application SDK; never substitute a locally recomputed traversal. The 12k-node
regression now exercises an actual linear chain in both directions.

## Cutover complete — `graphDeps.ts` deleted

`GraphProjection` now carries `edges` (document order; kind FromQuery|Join|Append|
SqlPlaceholder|QueryMap), `upstreamKeyMaps` per upstream root, and `basis` per requested
`basisRoots` (`GraphBasisResult` ok{defs,maps} | error — xref/missing/unknown refused;
Mapping definition fingerprints are Rust-owned, `key_map_definition_fingerprint`).
`packages/application/src/queries/graphEvidence.ts` binds each projection to the exact
`queries`/`key_maps` revision; readers (`upstreamOf`, `stepEdges`, `basisFor`,
`walkUpstreamFromProjection`, `directUpstreamIds`) and consumers throw
`GraphEvidenceError` on missing/stale evidence. There is no TS walk fallback. Async
orchestration (`ensure`) lives at the edges (preview run, Join navigation capture, render
debounce); render-path readers get `null` and refuse/hide explicitly.
Mapping create/apply/check consume the same Rust basis via the `mapping_*` Host commands.
