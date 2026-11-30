# Phase 1c – Graph Authority migration (increment)

The Rust `dwh-pipeline::graph_authoring` module is the canonical *read-only*
authoring projection. It tolerates unknown and external dependencies and cycles.
Compilation remains strict via existing `graph::topo_queries_from`.

`graph_project` is one lock-free RPC returning graph edges, unresolved identifiers,
and requested reverse closures in a single result (no all-pairs expansion). The Application SDK port does not
reimplement graph semantics and can be called by Desktop and CLI adapters.

## Not yet switched

Existing synchronous Query Editing and navigation functions still call
`graphDeps.ts`. They must not be deleted until edit transactions and render
consumers receive a coherent Rust projection (revision keyed and freshness
checked). This patch intentionally makes no claims of full Phase 1c completion.

## Verification

`cargo test -p dwh-pipeline` in `backend`, application typecheck and Desktop/CLI
smoke tests are required. The read-only endpoint does not perform edits.

## Additional batch scope (forward + reverse)

`graph_project` accepts `upstreamRoots` as well as `reverseRoots` in one Host call.
The authoring projection includes unresolved references rather than claiming a
compilable complete graph. Missing closure keys are an explicit error in the
Application SDK; never substitute a locally recomputed traversal. The 12k-node
regression now exercises an actual linear chain in both directions.

**Still not cut over:** Query removal and Join navigation are synchronous and
require an explicit immutable graph-evidence contract through their edit/revision
lifecycle. Do not delete `graphDeps.ts` until those callers use Rust evidence.
