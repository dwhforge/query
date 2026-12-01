import {
  attrsSummarySql,
  attrsJoinAnchoredSummarySql,
  CHECK_LEFT_QUERY_ID,
  CHECK_SUMMARY_QUERY_ID,
  cohortInspectionQuery,
  cohortPredicateForTarget,
  cohortPredicateFromAttrCells,
  cohortPredicateFromCells,
  deltaLabel,
  labMappingCheck,
  normalizeAttrsProjection,
  resolveInspectJoinLensTarget,
  workspaceForJoinAnchoredAttrsOverview,
} from "./mappingCheck";
import { QUALITY_JOIN } from "./mappingQuality";
import type { MappingCheck } from "../models/mappingCheck";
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

assert(deltaLabel("definition_changed").includes("definition"), "definition label");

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

