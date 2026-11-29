# Phase 1c — Query graph authority: cutover inventory

Baseline: `0b7452ba056a0fef4c1109ddc8b1aa5e6d9e1cc8`.
Status: first compiler-side consolidation in this patch; authoring cutover not complete. Phase 1b full product acceptance remains outstanding.

## Existing semantics are not interchangeable

`dwh-pipeline/src/graph.rs` extracts dependencies from lowered steps. `ObjectTarget::compiler_id()` refuses unresolved external targets; local dependencies are sorted and deduplicated. `references.rs` resolves project references and SQL xrefs before compilation. `reachable_from` permits a multi-node cycle as a reachability result; the topological compiler rejects cycles. A focused compile must ignore unrelated invalid drafts. An all-query compile must reject unknown dependencies; previously `topo_subset` silently skipped those dependencies.

`packages/application/src/queries/graphDeps.ts` instead works on editable documents, preserves encounter order, yields missing/external nodes, and optionally follows query-backed maps. Incomplete JOIN/Append drafts must remain editable. Neither compiler topological order nor an error on the entire document is a substitute for that authoring projection.

The first code slice replaces repeated dependency extraction in focused compilation with one indexed closure, then derives reachability or topological order from it. No new crate or RPC. Left JOIN expense classification also follows query-backed mappings, consistent with right closure. The TypeScript authoring algorithms are not yet removed.

## Deletion inventory for actual cutover

| Current code | Destination / exit requirement |
|---|---|
| `graphDeps.ts::extractQueryPlaceholders`, `stepUpstreamQueryIds`, `directUpstreamQueryIds` | One Rust extraction implementation over typed targets and SQL placeholders. Compiler and authoring apply different validation policies to the same extracted edges. Remove TS parsing and switch statements. |
| `graphDeps.ts::walkUpstreamQueries`, `downstreamQueryIds` | Rust closure/reverse reachability over extracted edges. Delete independent TS traversal. |
| `graphDeps.ts::basisQueryFingerprints` | Rust owns schema-basis evidence (Query and Mapping dependencies); generated result includes missing/external status. Mapping Create and Apply consume the same evidence. Do not maintain independent hash algorithms for the same authority. |
| `queries/operations.ts::protectedInputOwner`, `removalError`, `prepareRemoveQuery` | Use Rust authoring graph for durable owners and dependency-based removal consequences. Keep selection/display in TS. Actual destructive edit and revision authority move as one vertical workflow, not a disconnected graph preview. |
| `lib/previewTransport.ts::keyMapIdsNeededForFocus` | Replace graph walk with Rust-owned focus-closure mapping membership. Keep row stripping and IPC budgeting as transport policy. No extra full Mapping-row upload just to discover which rows to omit. |
| `queries/queryNavigation.ts` JOIN target basis | Rust-owned prefix/right-side dependency evidence, with intentional authoring scope and no unrelated validation. Keep tab destination, generation and navigation in TS. |
| `mappings/mappingCreate/service.ts` direct consumers and schema basis; `mappings/keyMap/applyPlan.ts` basis | Consume the same step-indexed edge evidence, including explicit missing/external states. |
| `mappings/mappingCheck.ts::inputRevisionReader` | Move dependency-based revision/comparability semantics together. Path-only warehouse versions and ApplyKeyMap remain limited until reliable content evidence exists. |
| `models/pipeline.ts::targetKey` | Keep only UI key formatting if needed; never use it as authoritative graph identity. Use typed generated ObjectTarget in graph evidence, not a second xref string grammar. |

## Delivery order and acceptance

1. Extend the existing Rust extractor rather than creating a separate authoring parser. Distinguish Query, Mapping, local and external targets and preserve step indices. Authoring may report missing targets and cycles without refusing unrelated draft work; compiler lowering/validation stays strict. Exercise local/external targets, SQL `{{query:...}}` / `{{xref:...}}`, query-backed maps, shared ancestors, cycles, duplicates and deep graphs in Rust fixtures.
2. Design one batched, generated authoring graph request/result for the existing SDK/Host boundary, using compact dependency inputs derived mechanically from generated models (no Mapping row bodies). A renderer cache may store Rust facts for an exact immutable graph revision, not independently infer edges. No per-row or per-render RPC, no new persistent Host editor state. Validate the actual payload/latency on a representative large document before cutting over Preview. For absent or stale facts, do not silently strip potentially needed rows; either wait for current evidence or refuse unsupported execution. This transport decision is still to be validated, not implemented in this patch.
3. Cut over one full consumer workflow and delete its old implementation in the same change. Keep explicitly local navigation/presentation behavior. Preserve draft editing, focused Preview, query-backed maps and external references. Verify removal plan and mutation against the same revision. Subsequent consumers use the same facts; once cut over, delete the TS domain graph module and obsolete exports. Avoid a permanent fallback graph.
4. Test actual Desktop and CLI workflows (including unrelated broken drafts, reference resolution, Prepare/No match, Mapping Create/Apply and protected removal), generated contract freshness, Rust tests, typecheck, and measure RPC count/bytes/latency. Do not declare Phase 1c complete before the deletion and product gates. Phase 1b acceptance and portable launch also remain open.

## Current patch limitations

The polling fix is independently applicable and tested using the local TypeScript loader. The Rust graph slice is source-reviewed and includes regression tests but cannot be compiled in this environment (no Cargo/Rust toolchain). Full React/Electron and production CI are unavailable here. Run `cargo test -p dwh-pipeline` from `backend`, and the full repository typecheck, unit/component and Electron suites before product acceptance. The full-graph unknown-dependency rejection is an intentional behavior correction; verify export and schema inference consumers.
