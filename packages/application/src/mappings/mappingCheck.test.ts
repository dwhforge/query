import {
  attrsSummarySql,
  attrsJoinAnchoredSummarySql,
  applyFrozenRemapToMap,
  assertRemapConfirmable,
  attributeDelta,
  buildCheckRun,
  checkDefinitionRevision,
  CHECK_LEFT_QUERY_ID,
  CHECK_SUMMARY_QUERY_ID,
  cohortInspectionQuery,
  cohortPredicateForTarget,
  cohortPredicateFromAttrCells,
  cohortPredicateFromCells,
  collectInputRevisions,
  deltaLabel,
  inputRevisionForQuery,
  keyMapRevision,
  labMappingCheck,
  normalizeAttrsProjection,
  resolveInspectJoinLensTarget,
  upsertAllowDecision,
  workspaceForJoinAnchoredAttrsOverview,
} from "./mappingCheck";
import { QUALITY_JOIN } from "./mappingQuality";
import type { CheckRun, MappingCheck } from "../models/mappingCheck";
import type { KeyMapDef, Workspace } from "../models/pipeline";
import { parseQualitySummary, SIGNALS } from "./mappingQuality";
import { validateKeyMapEntries } from "./keyMap";
import { parseScdBound } from "./scdBound";

function assert(v: unknown, msg: string) {
  if (!v) throw new Error(msg);
}

const map: KeyMapDef = {
  id: "map_quality_products",
  name: "m",
  entries: [
    { from_parts: ["a"], output_values: ["1"] },
    { from_parts: ["b"], output_values: ["2"] },
  ],
};

const r1 = keyMapRevision(map);
const r2 = keyMapRevision({
  ...map,
  entries: [
    { from_parts: ["a"], output_values: ["9"] },
    { from_parts: ["b"], output_values: ["2"] },
  ],
});
assert(r1 !== r2, "map revision changes when links change");

const rAttrs = keyMapRevision({
  ...map,
  entries: [{ from_parts: ["a"], output_values: ["1"], attrs: { reason: "x" } }, { from_parts: ["b"], output_values: ["2"] }],
});
assert(rAttrs !== r1, "map revision changes when attrs change");

const check = labMappingCheck();
const ws: Workspace = {
  focus_query_id: "quality_joined",
  key_maps: [map],
  queries: [
    {
      id: "quality_commercial",
      name: "c",
      steps: [{ type: "LoadCsv", payload: { path: "/tmp/c.csv" } }],
    },
    {
      id: "quality_catalog",
      name: "k",
      steps: [{ type: "LoadCsv", payload: { path: "/tmp/k.csv" } }],
    },
    {
      id: "quality_joined",
      name: "j",
      steps: [
        { type: "FromQuery", payload: { query_id: "quality_commercial" } },
        {
          type: "Join",
          payload: {
            right_query_id: "quality_catalog",
            join_type: "left",
            left_on: ["k"],
            right_on: ["id"],
          },
        },
      ],
    },
  ],
};

const fileRev = inputRevisionForQuery(ws, "quality_commercial");
assert(fileRev.revision == null, "CSV path-only → unknown revision");
assert(
  collectInputRevisions(ws, check).some((r) => r.revision == null),
  "lab inputs limited",
);

const runA = buildCheckRun({
  check,
  workspace: ws,
  map,
  cells: [
    {
      row: "Urea",
      column: "Urea",
      signal: "aligned_attributes",
      positions: 10,
      revenue: 0,
      samples: ["a"],
    },
  ],
  totalPositions: 10,
});
assert(runA.comparability.kind === "limited", "file loads → limited comparability");

const runB: CheckRun = {
  ...buildCheckRun({
    check,
    workspace: ws,
    map: { ...map, entries: [{ from_parts: ["a"], output_values: ["9"] }, { from_parts: ["b"], output_values: ["2"] }] },
    cells: runA.cells,
    totalPositions: 10,
  }),
  input_revisions: runA.input_revisions,
  comparability: { kind: "full" },
};
// With limited runs, Δ is limited
assert(attributeDelta(runA, runB) === "limited", "limited Δ when comparability limited");

const runFullA: CheckRun = { ...runA, comparability: { kind: "full" } };
const runFullB: CheckRun = {
  ...runB,
  comparability: { kind: "full" },
  check_definition_revision: runA.check_definition_revision,
};
assert(attributeDelta(runFullA, runFullB) === "mapping_changed", "Δ maps to mapping");

const check2 = { ...check, cohort_predicate: `"source_family" = 'X'` };
assert(
  checkDefinitionRevision(check) !== checkDefinitionRevision(check2),
  "cohort in definition revision",
);
const runDef: CheckRun = {
  ...runFullB,
  map_revision: runFullA.map_revision,
  input_revisions: runFullA.input_revisions,
  check_definition_revision: checkDefinitionRevision(check2),
};
assert(
  attributeDelta(runFullA, runDef) === "definition_changed",
  "definition change attributed",
);
assert(deltaLabel("definition_changed").includes("definition"), "definition label");

const freeze = {
  check_id: check.id,
  map_id: map.id,
  expected_map_revision: r1,
  expected_input_revisions: collectInputRevisions(ws, check),
  changes: [{ from: "a", to: "9" }],
  previewed_at: new Date().toISOString(),
};
assertRemapConfirmable(freeze, map, ws, check);
try {
  assertRemapConfirmable(
    { ...freeze, expected_map_revision: "stale" },
    map,
  );
  throw new Error("stale should refuse");
} catch (e) {
  assert(String(e).includes("preview"), "stale remap refused");
}
const next = applyFrozenRemapToMap(map, freeze, ws, check);
assert(
  next.entries.find((e) => e.from_parts?.[0] === "a")?.output_values?.[0] === "9",
  "remap applied",
);

const scdMap: KeyMapDef = {
  ...map,
  time_mode: "range_scd",
  entries: [
    { from_parts: ["a"], output_values: ["1"], attrs: { valid_from: "2024-01-01", valid_to: "2024-06-01" },
    },
  ],
};
{
  let refused = false;
  try {
    applyFrozenRemapToMap(scdMap, {
      ...freeze,
      map_id: scdMap.id,
      expected_map_revision: keyMapRevision(scdMap),
    });
  } catch (e) {
    refused = /static arity-1|not composite \/ range SCD/i.test(String(e));
  }
  assert(refused, "SCD batch remap refused by applyFrozenRemapToMap");
}

const allowed = upsertAllowDecision(check, '["Urea","Sulfur"]', "intentional");
assert(allowed.allow_decisions.length === 1, "allow on check");
try {
  upsertAllowDecision(check, "x", "  ");
  throw new Error("empty explanation must fail");
} catch (e) {
  assert(String(e).includes("explanation"), "allow needs explanation");
}

const pred = cohortPredicateFromCells([
  {
    sourceFamily: "Urea",
    targetFamily: "Urea",
    sourceGrade: "A",
    targetGrade: "A",
    method: "exact",
    signal: "aligned_attributes",
    positions: 3,
    revenue: 0,
    samples: ["k1", "k2"],
  },
]);
assert(pred.includes("source_family") && pred.includes("Urea"), "cohort from group dims");
assert(!pred.includes("IN ("), "cohort is not sample IN-list");

assert(SIGNALS.attribute_difference, "attribute_difference signal registered");
const fakeSummary = {
  columns: [
    { name: "source_family" },
    { name: "target_family" },
    { name: "source_grade" },
    { name: "target_grade" },
    { name: "decision_method" },
    { name: "signal" },
    { name: "positions" },
    { name: "total_positions" },
    { name: "revenue" },
    { name: "sample_keys" },
  ],
  rows: [
    ["A", "B", "—", "—", "rule", "attribute_difference", 2, 2, 0, '["x"]'],
  ],
  sql: "",
  truncated: false,
};
const parsed = parseQualitySummary(fakeSummary as never);
assert(parsed[0]?.signal === "attribute_difference", "parser accepts attribute_difference");

const scdOk = validateKeyMapEntries(
  [
    { from_parts: ["sku"], output_values: ["item"], attrs: { valid_from: "2024-01-01", valid_to: "2024-06-01" },
    },
    { from_parts: ["sku"], output_values: ["item2"], attrs: { valid_from: "2024-06-01", valid_to: "" },
    },
  ],
  1,
  { timeMode: "range_scd" },
);
assert(scdOk.ok, "non-overlapping SCD From duplicates allowed");

const scdBad = validateKeyMapEntries(
  [
    { from_parts: ["sku"], output_values: ["item"], attrs: { valid_from: "apple", valid_to: "banana" },
    },
  ],
  1,
  { timeMode: "range_scd" },
);
assert(!scdBad.ok, "non-date SCD bounds rejected");

assert(parseScdBound("2026-02-31") == null, "reject Feb 31");
assert(parseScdBound("2026-11-03T25:00:00") == null, "reject hour 25");
assert(parseScdBound("2026-11-03T10:00:00garbage") == null, "reject garbage");
assert(parseScdBound("2026-11-03T10:00:00+03:00") == null, "reject offset");
assert(parseScdBound("+") == null, "reject lone +");
assert(parseScdBound("2026-11-03T10:00:00.100Z") == null, "reject fractional v1");
const t0 = parseScdBound("2026-11-03T10:00:00")!;
const t1 = parseScdBound("2026-11-03T11:00:00")!;
assert(t1 - t0 === 3600_000, "timestamp keeps hour precision");

const up: Workspace = {
  focus_query_id: "down",
  key_maps: [],
  queries: [
    {
      id: "up",
      name: "up",
      steps: [{ type: "SqlModel", payload: { raw_sql: "SELECT 1 AS k" } }],
    },
    {
      id: "down",
      name: "down",
      steps: [{ type: "FromQuery", payload: { query_id: "up" } }],
    },
  ],
};
const d1 = inputRevisionForQuery(up, "down");
const up2: Workspace = {
  ...up,
  queries: [
    {
      id: "up",
      name: "up",
      steps: [{ type: "SqlModel", payload: { raw_sql: "SELECT 2 AS k" } }],
    },
    up.queries[1]!,
  ],
};
const d2 = inputRevisionForQuery(up2, "down");
assert(d1.revision && d2.revision && d1.revision !== d2.revision, "upstream in digest");

assert(
  cohortPredicateForTarget("SKU-1").includes("canonical_key"),
  "target cohort",
);

{
  const hostWs: Workspace = {
    focus_query_id: "pos_mapped",
    key_maps: [],
    queries: [
      {
        id: "pos_mapped",
        name: "pos_mapped",
        steps: [
          { type: "LoadParquet", payload: { path: "a.parquet" } },
          {
            type: "ApplyKeyMap",
            payload: {
              columns: ["sku_code"],
              map_id: "map_pos",
              entries: [{ from_parts: ["CC-1"], output_values: ["WH-BEV-1101"] }],
            },
          },
          {
            type: "Join",
            payload: {
              right_query_id: "wms",
              join_type: "left",
              left_on: ["item_code"],
              right_on: ["item_code"],
            },
          },
        ],
      },
    ],
  };
  const attrsCheck: MappingCheck = {
    ...labMappingCheck(),
    id: "check_attrs",
    map_id: "map_pos",
    input_refs: ["pos_mapped"],
    cohort_predicate: cohortPredicateFromAttrCells("item_code", "item_code", [
      {
        sourceFamily: "WH-BEV-1101",
        targetFamily: "WH-BEV-1101",
        sourceGrade: "—",
        targetGrade: "—",
        method: "rule",
        signal: "aligned_attributes",
        positions: 1,
        revenue: 0,
        samples: ["WH-BEV-1101"],
      },
    ]),
    projection: {
      kind: "attrs",
      host_query_id: "pos_mapped",
      left_attr: "item_code",
      right_attr: "item_code",
      sample_column: "item_code",
      left_attrs: ["item_code"],
      right_attrs: ["item_code"],
      sample_columns: ["item_code"],
    },
  };
  const sample = cohortInspectionQuery(hostWs, attrsCheck);
  const apply = sample.steps.find((s) => s.type === "ApplyKeyMap");
  assert(apply?.type === "ApplyKeyMap", "inspect keeps ApplyKeyMap");
  if (apply?.type === "ApplyKeyMap") {
    assert(
      (apply.payload.entries ?? []).some(
        (e) => e.output_values?.[0] === "WH-BEV-1101",
      ),
      "inspect must not wipe host KeyMap entries",
    );
  }
  assert(
    sample.steps.some((s) => s.type === "Filter"),
    "inspect adds cohort Filter",
  );
}

{
  const labWs: Workspace = {
    focus_query_id: QUALITY_JOIN,
    key_maps: [],
    queries: [
      {
        id: QUALITY_JOIN,
        name: "joined",
        steps: [
          { type: "LoadParquet", payload: { path: "a.parquet" } },
          {
            type: "Join",
            payload: {
              right_query_id: "dim",
              join_type: "left",
              left_on: ["sku"],
              right_on: ["id"],
            },
          },
        ],
      },
    ],
  };
  const labInspect = cohortInspectionQuery(labWs, {
    ...labMappingCheck(),
    cohort_predicate: `signal = 'aligned_attributes'`,
  });
  assert(
    labInspect.steps.every((s) => s.type !== "Join"),
    "lab inspect is SqlModel wrapper",
  );
  const lens = resolveInspectJoinLensTarget(labWs, labInspect);
  assert(lens?.hostQueryId === QUALITY_JOIN, "lab lens → QUALITY_JOIN");
  assert(lens?.joinStepIndex === 1, "lab join step index");
  assert(lens?.leftOn[0] === "sku", "lab left_on");
  assert(lens?.rightOn[0] === "id", "lab right_on");
  assert(lens?.rightQueryId === "dim", "lab right query");
  assert(lens?.joinType === "left", "lab join type");
  // Cohort lives in SqlModel WHERE; Lens ON keys come from QUALITY_JOIN.
  const sql = labInspect.steps[0];
  assert(sql?.type === "SqlModel", "lab inspect SqlModel");
  if (sql?.type === "SqlModel") {
    assert(
      /aligned_attributes/.test(sql.payload.raw_sql),
      "inspect embeds cohort predicate",
    );
    assert(
      sql.payload.raw_sql.includes(`{{query:${QUALITY_JOIN}}}`),
      "inspect reads QUALITY_JOIN",
    );
  }
}

{
  const sql = attrsSummarySql("host", "left_a", "right_a", "left_a");
  assert(sql.includes("group_count"), "attrs sql exposes group_count");
  assert(sql.includes("LIMIT 40"), "attrs sql self-limits under preview window");
  assert(sql.includes("stats AS"), "attrs sql has stats CTE");
}

{
  const joinSql = attrsJoinAnchoredSummarySql({
    leftQueryId: CHECK_LEFT_QUERY_ID,
    rightQueryId: "dim",
    leftOn: ["ext_offer_id", "as_of_day"],
    rightOn: ["offer_id", "as_of_day"],
    leftAttrs: ["ext_offer_id", "as_of_day"],
    rightAttrs: ["company_name"],
    sampleColumns: ["ext_offer_id", "as_of_day"],
  });
  assert(joinSql.includes("LEFT JOIN"), "join-anchored rebuilds Join");
  assert(joinSql.includes("concat_ws"), "tuple axis uses concat_ws");
  assert(joinSql.includes("company_name"), "right attr from right side");
  assert(
    !joinSql.includes("hostResultMode"),
    "no host-result flag in SQL",
  );

  const ws: Workspace = {
    focus_query_id: "host",
    key_maps: [],
    queries: [
      {
        id: "host",
        name: "host",
        steps: [
          { type: "LoadParquet", payload: { path: "a.parquet" } },
          {
            type: "Join",
            payload: {
              right_query_id: "dim",
              join_type: "left",
              left_on: ["ext_offer_id", "as_of_day"],
              right_on: ["offer_id", "as_of_day"],
            },
          },
        ],
      },
      {
        id: "dim",
        name: "dim",
        steps: [{ type: "LoadParquet", payload: { path: "b.parquet" } }],
      },
    ],
  };
  const overview = workspaceForJoinAnchoredAttrsOverview(ws, {
    hostQueryId: "host",
    joinStepIndex: 1,
    rightQueryId: "dim",
    leftOn: ["ext_offer_id", "as_of_day"],
    rightOn: ["offer_id", "as_of_day"],
    leftAttrs: ["ext_offer_id", "as_of_day"],
    rightAttrs: ["company_name"],
    sampleColumns: ["ext_offer_id", "as_of_day"],
  });
  assert(overview.focus_query_id === CHECK_SUMMARY_QUERY_ID, "focus summary");
  assert(
    overview.queries.some((q) => q.id === CHECK_LEFT_QUERY_ID),
    "ephemeral left",
  );
  const leftQ = overview.queries.find((q) => q.id === CHECK_LEFT_QUERY_ID)!;
  assert(leftQ.steps.length === 1, "left stops before Join");

  const soft = normalizeAttrsProjection({
    kind: "attrs",
    host_query_id: "h",
    left_attr: "a",
    right_attr: "b",
    sample_column: "a",
    left_attrs: [],
    right_attrs: [],
    sample_columns: [],
  });
  assert(soft.kind === "attrs" && soft.left_attrs[0] === "a", "soft left");
  assert(soft.kind === "attrs" && soft.right_attrs[0] === "b", "soft right");
}

console.log("mappingCheck.test.ts: ok");

// Canonical row encoding: neither delimiter content nor whitespace can alias another row.
{
  const make = (value: string, attrs: Record<string, string>): KeyMapDef => ({
    ...map, entries: [{ from_parts: ["a"], output_values: [value], attrs }],
  });
  assert(keyMapRevision(make("x", { a: "b;c=d" })) !== keyMapRevision(make("x", { a: "b", c: "d" })),
    "attribute delimiters cannot alias a different map");
  assert(keyMapRevision(make("x", {})) !== keyMapRevision(make(" x ", {})), "output whitespace is semantic");
  assert(keyMapRevision(make("x", { a: "b", c: "d" })) === keyMapRevision(make("x", { c: "d", a: "b" })), "attribute order is irrelevant");
  assert(keyMapRevision(map) === keyMapRevision({ ...map, entries: [...map.entries].reverse() }), "row order is irrelevant");
  assert(attributeDelta({ ...runFullA, map_revision: "map:old:n=2:h=42" }, runFullB) === "limited", "revision encoding change is not a data change");
}

// Shared ancestors are not cycles. Cycles and unknown inputs are never full evidence.
{
  const graph: Workspace = { focus_query_id: "root", key_maps: [], queries: [
    { id: "leaf", name: "leaf", steps: [{ type: "SqlModel", payload: { raw_sql: "SELECT 1" } }] },
    { id: "left", name: "left", steps: [{ type: "FromQuery", payload: { query_id: "leaf" } }] },
    { id: "right", name: "right", steps: [{ type: "SqlModel", payload: { raw_sql: "SELECT * FROM {{query:leaf}}" } }] },
    { id: "root", name: "root", steps: [{ type: "FromQuery", payload: { query_id: "left" } }, { type: "Append", payload: { other_query_ids: ["right"] } }] },
  ] };
  const r = inputRevisionForQuery(graph, "root");
  assert(r.revision !== null, "diamond graph is not a cycle");
  const changed: Workspace = { ...graph, queries: graph.queries.map(q => q.id === "leaf" ? { ...q, steps: [{ type: "SqlModel", payload: { raw_sql: "SELECT 2" } }] } : q) };
  assert(inputRevisionForQuery(changed, "root").revision !== r.revision, "shared dependency changes propagate");
  const cyclic: Workspace = { ...graph, queries: graph.queries.map(q => q.id === "leaf" ? { ...q, steps: [{ type: "FromQuery", payload: { query_id: "root" } }] } : q) };
  assert(inputRevisionForQuery(cyclic, "root").revision === null, "cycle has unknown revision");
  const unresolved: Workspace = { ...graph, queries: graph.queries.map(q => q.id === "right" ? { ...q, steps: [{ type: "SqlModel", payload: { raw_sql: "SELECT * FROM {{query:leaf}}, {{xref:unknown}}" } }] } : q) };
  assert(inputRevisionForQuery(unresolved, "root").revision === null, "mixed unsupported placeholders remain limited");
}

// Scalar remap must not silently discard the other outputs of a tuple map.
{
  const multi: KeyMapDef = { ...map, output_columns: ["id", "region"], entries: [{ from_parts: ["a"], output_values: ["1", "US"] }] };
  let refused = false;
  try { applyFrozenRemapToMap(multi, { ...freeze, expected_map_revision: keyMapRevision(multi) }); }
  catch (e) { refused = /single-output/.test(String(e)); }
  assert(refused, "scalar frozen remap refuses multi-output map");
}

// Query steps alone are not a content revision for applied Mapping rows.
{
  const graph: Workspace = { focus_query_id: "mapped", key_maps: [map], queries: [{ id: "mapped", name: "mapped", steps: [
    { type: "SqlModel", payload: { raw_sql: "SELECT 1" } },
    { type: "ApplyKeyMap", payload: { map_id: map.id, columns: ["id"], entries: [] } },
  ] }] };
  assert(inputRevisionForQuery(graph, "mapped").revision === null, "applied map input content is not tracked");
}
