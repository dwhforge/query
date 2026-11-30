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
