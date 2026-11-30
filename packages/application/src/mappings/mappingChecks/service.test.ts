/**
 * Presentation / orchestration helpers only (ADR-0056). Authority for check creation, CheckRun
 * recording, comparability/attribution, allow decisions and Confirm gates is Rust
 * (`mapping_check_gate`; tests in `dwh-pipeline::mapping_check` and `dwh-engine::mapping_check_remap`).
 */
import {
  aggregateCellsFromOverview,
  confirmContextStillValid,
  describeRecordedRun,
  findJoinHostsForMap,
  frozenRemapFingerprint,
  inferCheckAttrsFromJoin,
  resolveActiveMappingCheck,
  stageFrozenRemapChanges,
  summarizeCellDeltas,
} from "./service";
import { labMappingCheck } from "../mappingCheck";
import { keyMapBindingFingerprint } from "../keyMap/index";
import type { KeyMapDef, QueryDef } from "../../models/pipeline";
import type { CheckRun } from "../../models/mappingCheck";
import type { FrozenRemapPreview } from "../../models/mappingCheck";

function assert(cond: boolean, msg: string) {
  if (!cond) throw new Error(msg);
}

const map = {
  id: "map_actual",
  name: "Actual",
  entries: [{ from_parts: ["x"], output_values: ["B"] }],
  storage: { kind: "seed" as const },
};
const project = { id: "p1" };
const frozen: FrozenRemapPreview = {
  check_id: "check_lab_quality",
  map_id: map.id,
  expected_map_revision: "v3:map:rust-minted",
  expected_input_revisions: [],
  changes: [{ from: "x", to: "NEW" }],
  previewed_at: "2026-01-01T00:00:00.000Z",
};

assert(resolveActiveMappingCheck([]) === null, "empty");
const lab = resolveActiveMappingCheck([labMappingCheck()]);
assert(lab != null && lab.id === "check_lab_quality", "lab alone");
{
  const user = { ...labMappingCheck(), id: "check_mapping", name: "user" };
  assert(resolveActiveMappingCheck([labMappingCheck(), user])?.id === "check_mapping", "user check preferred over lab");
}

// Join hosts are a pure filter over the Host `joinBindings` index (the wiring decision is Rust).
{
  const mk = (id: string): QueryDef => ({ id, name: id, steps: [] } as QueryDef);
  const queries = [mk("host_a"), mk("host_b")];
  const bindings = [
    { hostQueryId: "host_a", joinStepIndex: 2, rightQueryId: "dim", leftOn: ["k"], rightOn: ["id"], mapId: "map_actual" },
    { hostQueryId: "host_b", joinStepIndex: 1, rightQueryId: "dim", leftOn: ["k"], rightOn: ["id"], mapId: "map_other" },
    { hostQueryId: "gone", joinStepIndex: 0, rightQueryId: "dim", leftOn: ["k"], rightOn: ["id"], mapId: "map_actual" },
  ];
  const hosts = findJoinHostsForMap(queries, bindings, "map_actual");
  assert(hosts.length === 1 && hosts[0]!.host.id === "host_a" && hosts[0]!.joinStepIndex === 2, "bound host only");
  assert(findJoinHostsForMap(queries, bindings, "map_unrelated").length === 0, "unrelated map has no hosts");
  assert(findJoinHostsForMap(queries, [], "map_actual").length === 0, "no index → no hosts (never guessed)");
}

// Wording of a Host-recorded run (attribution/comparability are Rust values).
{
  const run = (positions: number, extra: Partial<CheckRun> = {}): CheckRun => ({
    id: "r", check_id: "c", ran_at: "t", map_revision: "m", input_revisions: [], check_definition_revision: "d",
    comparability: { kind: "full" }, cells: [], total_positions: positions, ...extra,
  } as CheckRun);
  const first = describeRecordedRun({ run: run(10), mappingChecks: [], mappingCheckRuns: [] } as never);
  assert(first.startsWith("CheckRun recorded"), first);
  const second = describeRecordedRun({
    run: run(12), previous: run(10), attribution: "mapping_changed", mappingChecks: [], mappingCheckRuns: [],
  } as never);
  assert(second.includes("Mapping changed") && second.includes("positions 10 → 12"), second);
  const limited = describeRecordedRun({
    run: run(12, { comparability: { kind: "limited", reason: "file loads" } } as never), previous: run(10),
    attribution: "limited", mappingChecks: [], mappingCheckRuns: [],
  } as never);
  assert(limited.includes("(file loads)") && !limited.includes("groups "), `no group Δ under limited comparability: ${limited}`);
}
{
  const cells = aggregateCellsFromOverview([{ sourceFamily: "A", targetFamily: "B", signal: "mismatch", positions: 3, revenue: 0, samples: ["k"] }]);
  assert(cells[0]!.row === "A" && cells[0]!.column === "B", "overview → aggregate cell axes");
}

{
  const note = summarizeCellDeltas(
    [{ row: "A", column: "B", signal: "mismatch", positions: 100 }],
    [{ row: "A", column: "A", signal: "aligned", positions: 100 }],
  );
  assert(
    note != null && note.includes("mismatch") && note.includes("aligned") && (note.includes("100→0") || note.includes("0→100")),
    `full matrix appear/disappear: ${note}`,
  );
}

// Post-await Confirm context: project / freeze / binding / Rust revision must still match.
{
  const fp = frozenRemapFingerprint(frozen);
  assert(frozenRemapFingerprint({ ...frozen, changes: [...frozen.changes] }) === fp, "fingerprint stable on clone");
  assert(frozenRemapFingerprint({ ...frozen, changes: [{ from: "x", to: "OTHER" }] }) !== fp, "fingerprint moves when changes move");
  const binding = keyMapBindingFingerprint(map as never);
  const base = {
    frozenAtStart: frozen, liveFrozen: frozen, projectIdAtStart: project.id, liveProjectId: project.id,
    bindingAtStart: binding, liveMap: map as never, bindingOf: keyMapBindingFingerprint,
    liveMapRevision: frozen.expected_map_revision,
  };
  assert(confirmContextStillValid(base) == null, "same context ok");
  assert(confirmContextStillValid({ ...base, liveProjectId: "other-project" }) != null, "project switch refused");
  assert(confirmContextStillValid({ ...base, liveFrozen: null }) != null, "cleared freeze refused");
  assert(confirmContextStillValid({ ...base, liveFrozen: { ...frozen, changes: [{ from: "x", to: "Z" }] } }) != null, "mutated freeze refused");
  assert(confirmContextStillValid({ ...base, liveMapRevision: "v3:map:moved" }) != null, "Rust map revision moved refused");
  const rebound = { ...map, storage: { kind: "source" as const, connection_id: "c2", schema: "s", table: "t2" } };
  assert(confirmContextStillValid({ ...base, liveMap: rebound as never }) != null, "binding change refused");
}

{
  const companyMap = {
    id: "map_co",
    name: "Companies",
    from_columns: ["ext_code"],
    entries: [],
    storage: { kind: "seed" as const },
  } as KeyMapDef;
  const inferred = inferCheckAttrsFromJoin({
    map: companyMap,
    leftOn: ["ext_code"],
    rightOn: ["id"],
    leftColumns: ["ext_code", "dirty_name", "qty"],
    rightColumns: ["id", "company_name", "region"],
  });
  assert(inferred.rightAttrs[0] === "company_name", "prefer name-like right");
  assert(inferred.leftAttrs[0] !== "ext_code" || inferred.rightAttrs[0] !== "id", "not bare ON×ON");
  assert(inferred.onOnFallback === false, "found labels");
  assert(inferred.confidence === "high", "high when name-like right");
}

{
  const compositeMap = {
    id: "map_offer",
    name: "Offers",
    from_columns: ["ext_offer_id", "as_of_day"],
    entries: [],
    storage: { kind: "seed" as const },
  } as KeyMapDef;
  const inferred = inferCheckAttrsFromJoin({
    map: compositeMap,
    leftOn: ["ext_offer_id", "as_of_day"],
    rightOn: ["offer_id", "as_of_day"],
    leftColumns: ["ext_offer_id", "as_of_day", "channel"],
    rightColumns: ["offer_id", "as_of_day", "product_name"],
  });
  assert(
    inferred.leftAttrs.join(",") === "ext_offer_id,as_of_day",
    "composite left keeps date in tuple",
  );
  assert(inferred.rightAttrs[0] === "product_name", "right name-like");
  assert(inferred.sampleColumns.length === 2, "sample = left grain");
}

{
  const bare = inferCheckAttrsFromJoin({
    map: map as KeyMapDef,
    leftOn: ["sku"],
    rightOn: ["id"],
    leftColumns: ["sku"],
    rightColumns: ["id"],
  });
  assert(bare.onOnFallback === true, "ON×ON flagged");
  assert(bare.confidence === "low", "low confidence");
}

console.log("mappingChecks/service.test.ts: ok");

// Batch staging uses last-write-wins, retaining first insertion order.
{
  const staged = stageFrozenRemapChanges(frozen, ["x", "new", "x", "", "new"], ["B", "1", "C", "ignored", "2"]);
  assert(staged.changes.filter(c => c.from === "x").length === 1, "staging does not duplicate an existing From");
  assert(staged.changes.find(c => c.from === "x")?.to === "C", "last edit wins");
  assert(staged.changes.find(c => c.from === "new")?.to === "2", "new staged entry updates in place");
  assert(staged.changes.at(-1)?.from === "new", "updated key retains its initial position");
}
