/**
 * Presentation helpers only (ADR-0056). Planning, validation, evidence, live-schema gate and commit
 * semantics are tested in Rust (`dwh-pipeline::mapping_create`, `dwh-host` `mapping_create_plan`).
 */
import {
  excludedByLastFields,
  isLocalQueryId,
  listLocalQueries,
  plannedOutputColumns,
  restoresForPair,
  selectableOutputColumns,
  workspaceQueryDefsFingerprint,
} from "./service";
import type { QueryDef, Workspace } from "../../models/pipeline";
import type { SchemaEvidence } from "./types";

function assert(cond: boolean, msg: string) {
  if (!cond) throw new Error(msg);
}

const supplier: QueryDef = {
  id: "supplier_products",
  name: "supplier_products",
  steps: [
    { type: "FromQuery", payload: { query_id: "raw_supplier" } },
    { type: "SelectColumns", payload: { columns: ["product_name", "category"] } },
  ],
};
const xref: QueryDef = { id: "xref:other::q", name: "q", steps: [] } as QueryDef;
const workspace: Workspace = { queries: [supplier, xref], focus_query_id: "supplier_products", key_maps: [] };

assert(listLocalQueries(workspace).length === 1, "xref queries are not local pickers");
assert(isLocalQueryId("q") && !isLocalQueryId("xref:a::b") && !isLocalQueryId("  "), "local id filter");

{
  const excluded = excludedByLastFields(supplier, ["product_name", "category", "supplier_id", "product_code"]);
  assert(excluded.includes("supplier_id") && excluded.includes("product_code") && excluded.length === 2, "excluded by last Fields");
  assert(excludedByLastFields({ ...supplier, steps: [supplier.steps[0]!] }, ["a"]).length === 0, "no Fields → nothing excluded");
}

{
  const ev: SchemaEvidence = { queryId: "supplier_products", outputColumns: ["product_name", "category"], upstreamColumns: null, digest: "d", basisQueryDefs: {} };
  assert(selectableOutputColumns(ev, ["Category", "supplier_id"]).join() === "product_name,category,supplier_id", "selectable = observed ∪ restores, case-insensitive unique");
  const planned = plannedOutputColumns(ev, [{ queryId: "supplier_products", columns: [], before: [], after: ["product_name", "supplier_id"] }]);
  assert(planned.join() === "product_name,supplier_id", "planned output follows the Rust patch");
  assert(plannedOutputColumns(ev, []).join() === "product_name,category", "no patch → observed output");
}

{
  const pruned = restoresForPair(
    { supplier_products: ["supplier_id"], catalog_products: ["product_id"], gone_target: ["x"] },
    "supplier_products",
    "catalog_products",
  );
  assert(pruned.gone_target === undefined, "orphan restore dropped");
  assert(pruned.catalog_products?.[0] === "product_id", "active target kept");
}

{
  const fp = workspaceQueryDefsFingerprint(workspace);
  const moved = { ...workspace, queries: [{ ...supplier, steps: [supplier.steps[0]!] }, xref] } as Workspace;
  assert(fp !== workspaceQueryDefsFingerprint(moved), "drift trigger moves with query steps");
  assert(fp === workspaceQueryDefsFingerprint({ ...workspace, queries: [...workspace.queries].reverse() }), "order independent");
}

console.log("mappingCreate/service.test.ts: ok");
