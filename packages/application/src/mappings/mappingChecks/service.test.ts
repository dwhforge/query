import {
  allowCheckDifference,
  applyConfirmRemapOntoProject,
  confirmContextStillValid,
  confirmFrozenCheckRemap,
  createMappingCheck,
  dirtyDeltaFromFrozenRemap,
  findJoinHostsForMap,
  frozenRemapFingerprint,
  inferCheckAttrsFromJoin,
  recordCheckRun,
  resolveActiveMappingCheck,
  stageFrozenRemapChanges,
  summarizeCellDeltas,
  unrelatedDraftBlocksConfirm,
} from "./service";
import { keyMapRevision, labMappingCheck } from "../mappingCheck";
import { keyMapBindingFingerprint } from "../keyMap/index";
import type { KeyMapDef, Project, QueryDef } from "../../models/pipeline";

function assert(cond: boolean, msg: string) {
  if (!cond) throw new Error(msg);
}

const map = {
  id: "map_actual",
  name: "Actual",
  entries: [{ from_parts: ["x"], output_values: ["B"] }],
  storage: { kind: "seed" as const },
};

const mapUnrelated = {
  id: "map_unrelated",
  name: "Unrelated",
  entries: [{ from_parts: ["z"], output_values: ["9"] }],
  storage: { kind: "seed" as const },
};

const joinQuery: QueryDef = {
  id: "q_host",
  name: "host",
  steps: [
    {
      type: "ApplyKeyMap",
      payload: {
        map_id: "map_actual",
        columns: ["sku"],
        entries: [{ from_parts: ["x"], output_values: ["B"] }],
      },
    },
    {
      type: "Join",
      payload: {
        right_query_id: "q_right",
        join_type: "left",
        left_on: ["sku"],
        right_on: ["id"],
      },
    },
  ],
};

assert(resolveActiveMappingCheck([]) === null, "empty");
const lab = resolveActiveMappingCheck([labMappingCheck()]);
assert(lab != null && lab.id === "check_lab_quality", "lab alone");
{
  const userCheck = {
    ...labMappingCheck(),
    id: "check_user",
    map_id: "map_actual",
    projection: {
      kind: "attrs" as const,
      host_query_id: "q_host",
      left_attr: "sku",
      right_attr: "id",
      sample_column: "sku",
      left_attrs: ["sku"],
      right_attrs: ["id"],
      sample_columns: ["sku"],
    },
  };
  const active = resolveActiveMappingCheck([labMappingCheck(), userCheck]);
  assert(active?.id === "check_user", "user check preferred over lab");
}

{
  const hosts = findJoinHostsForMap([joinQuery], "map_actual");
  assert(hosts.length === 1 && hosts[0]!.host.id === "q_host", "host for map");
  assert(
    findJoinHostsForMap([joinQuery], "map_unrelated").length === 0,
    "unrelated map has no host",
  );
}

// Apply after Join / wrong column must not count as a host (strict key-link).
{
  const afterJoin: QueryDef = {
    id: "q_late",
    name: "late",
    steps: [
      {
        type: "Join",
        payload: {
          right_query_id: "q_right",
          join_type: "left",
          left_on: ["sku"],
          right_on: ["id"],
        },
      },
      {
        type: "ApplyKeyMap",
        payload: {
          map_id: "map_actual",
          columns: ["sku"],
          entries: [],
        },
      },
    ],
  };
  assert(
    findJoinHostsForMap([afterJoin], "map_actual").length === 0,
    "Apply after Join is not a host",
  );

  const wrongCol: QueryDef = {
    id: "q_ch",
    name: "ch",
    steps: [
      {
        type: "ApplyKeyMap",
        payload: {
          map_id: "map_actual",
          columns: ["channel"],
          entries: [],
        },
      },
      {
        type: "Join",
        payload: {
          right_query_id: "q_right",
          join_type: "left",
          left_on: ["sku"],
          right_on: ["id"],
        },
      },
    ],
  };
  assert(
    findJoinHostsForMap([wrongCol], "map_actual").length === 0,
    "Apply on non-Join key is not a host",
  );
}

{
  const created = createMappingCheck({
    checks: [],
    keyMaps: [mapUnrelated as never, map as never],
    queries: [joinQuery],
    mapId: "map_actual",
    hostQueryId: "q_host",
    leftAttr: "sku",
    rightAttr: "id",
  });
  assert(created.ok === true, "create ok");
  if (created.ok) {
    assert(created.check.map_id === "map_actual", "bound to actual map");
    assert(
      created.check.projection.kind === "attrs" &&
        created.check.projection.host_query_id === "q_host",
      "host",
    );
  }
}

{
  const wrong = createMappingCheck({
    checks: [],
    keyMaps: [map as never, mapUnrelated as never],
    queries: [joinQuery],
    mapId: "map_unrelated",
    hostQueryId: "q_host",
    leftAttr: "sku",
    rightAttr: "id",
  });
  assert(wrong.ok === false, "refuse unrelated map on this Join host");
}

{
  const noMap = createMappingCheck({
    checks: [],
    keyMaps: [],
    queries: [joinQuery],
    mapId: "missing",
    hostQueryId: "q_host",
    leftAttr: "sku",
    rightAttr: "id",
  });
  assert(noMap.ok === false, "needs map");
}

const check = labMappingCheck();
const project = {
  id: "p",
  name: "t",
  connections: [],
  sources: [],
  workspace: { queries: [joinQuery], focus_query_id: "q_host", key_maps: [map] },
  dbt_target: "v1",
  mapping_checks: [check],
  mapping_check_runs: [],
} as Project;

const recorded = recordCheckRun({
  project,
  check,
  cells: [
    {
      sourceFamily: "A",
      targetFamily: "B",
      signal: "mismatch",
      positions: 10000,
      revenue: 10,
      samples: ["x"],
    },
  ],
  totalPositions: 10000,
});
assert(recorded.run.total_positions === 10000, "run positions");
assert(recorded.mapping_check_runs.length === 1, "one run");

const recorded2 = recordCheckRun({
  project: {
    ...project,
    mapping_check_runs: recorded.mapping_check_runs,
  },
  check,
  cells: [
    {
      sourceFamily: "A",
      targetFamily: "B",
      signal: "mismatch",
      positions: 2000,
      revenue: 10,
      samples: ["x"],
    },
  ],
  totalPositions: 10000,
});
// Lab fixture inputs are not versionable → limited attribution; no group Δ claimed.
assert(
  recorded2.deltaNote.includes("Limited") ||
    recorded2.deltaNote.includes("10000"),
  `delta note recorded: ${recorded2.deltaNote}`,
);
assert(
  !recorded2.deltaNote.includes("groups "),
  `no group Δ under limited comparability: ${recorded2.deltaNote}`,
);

{
  const note = summarizeCellDeltas(
    [{ row: "A", column: "B", signal: "mismatch", positions: 10000 }],
    [{ row: "A", column: "B", signal: "mismatch", positions: 2000 }],
  );
  assert(note != null && note.includes("10000→2000"), `summarize ${note}`);
}

const allowed = allowCheckDifference({
  checks: [check],
  checkId: check.id,
  groupKey: "A→B",
  explanation: "ok",
});
assert(allowed.ok === true, "allow");
if (allowed.ok) {
  assert(allowed.mapping_checks[0].allow_decisions.length === 1, "decision");
}

const frozen = stageFrozenRemapChanges(
  {
    check_id: check.id,
    map_id: map.id,
    expected_map_revision: keyMapRevision(map as never),
    expected_input_revisions: [],
    changes: [],
    previewed_at: "t",
  },
  ["x"],
  ["NEW"],
);
assert(frozen.changes.length === 1 && frozen.changes[0].to === "NEW", "stage");

{
  const confirmed = confirmFrozenCheckRemap({
    frozen,
    workspace: project.workspace,
    checks: [check],
  });
  assert(confirmed.ok === true, "confirm ok");
  if (confirmed.ok) {
    assert(
      confirmed.nextMap.entries.some((e) => e.from_parts?.[0] === "x" && e.output_values?.[0] === "NEW"),
      "map updated",
    );
    assert(confirmed.dirtyDelta.upserts.length === 1, "dirty upserts");
    const fold = applyConfirmRemapOntoProject(project, {
      opId: "op1",
      nextMap: confirmed.nextMap as never,
      dirtyDelta: confirmed.dirtyDelta,
      message: confirmed.message,
      projectIdAtStart: project.id,
      bindingAtStart: keyMapBindingFingerprint(map as never),
      expectedMapRevision: frozen.expected_map_revision,
    });
    assert(fold.result.status === "applied", "reducer apply ok");
    if (fold.result.status === "applied") {
      const apply = fold.project.workspace.queries[0]?.steps.find(
        (s) => s.type === "ApplyKeyMap",
      );
      assert(apply?.type === "ApplyKeyMap", "apply step");
      if (apply?.type === "ApplyKeyMap") {
        assert(
          (apply.payload.entries ?? []).some(
            (e) => e.from_parts?.[0] === "x" && e.output_values?.[0] === "NEW",
          ),
          "ApplyKeyMap snapshot synced on confirm path",
        );
      }
    }
    const staleProject = applyConfirmRemapOntoProject(project, {
      opId: "op2",
      nextMap: confirmed.nextMap as never,
      dirtyDelta: confirmed.dirtyDelta,
      message: confirmed.message,
      projectIdAtStart: "other",
      bindingAtStart: keyMapBindingFingerprint(map as never),
      expectedMapRevision: frozen.expected_map_revision,
    });
    assert(
      staleProject.result.status === "stale" &&
        staleProject.project === project,
      "stale project id leaves project untouched",
    );
    const staleRev = applyConfirmRemapOntoProject(project, {
      opId: "op3",
      nextMap: confirmed.nextMap as never,
      dirtyDelta: confirmed.dirtyDelta,
      message: confirmed.message,
      projectIdAtStart: project.id,
      bindingAtStart: keyMapBindingFingerprint(map as never),
      expectedMapRevision: "map:outdated",
    });
    assert(
      staleRev.result.status === "stale" && staleRev.project === project,
      "stale revision leaves project untouched",
    );
  }
}

// Confirm dirtyDelta preserves attrs + baselines from prior rows.
{
  const richMap = {
    id: "map_rich",
    name: "Rich",
    editable_columns: ["note"],
    entries: [
      { from_parts: ["x"], output_values: ["OLD"], attrs: { note: "keep"  } },
      { from_parts: ["y"], output_values: ["Y1"], attrs: { note: "other"  } },
    ],
    storage: { kind: "seed" as const },
  };
  const richFrozen = stageFrozenRemapChanges(
    {
      check_id: check.id,
      map_id: richMap.id,
      expected_map_revision: keyMapRevision(richMap as never),
      expected_input_revisions: [],
      changes: [],
      previewed_at: "t",
    },
    ["x"],
    ["NEW"],
  );
  const delta = dirtyDeltaFromFrozenRemap(
    richMap as never,
    richFrozen.changes,
    {
      ...richMap,
      entries: [
        { from_parts: ["x"], output_values: ["NEW"], attrs: { note: "keep"  } },
        { from_parts: ["y"], output_values: ["Y1"], attrs: { note: "other"  } },
      ],
    } as never,
  );
  assert(delta.upserts.length === 1, "only remapped From upserted");
  assert(
    delta.upserts[0]!.output_values?.[0] === "NEW" && delta.upserts[0]!.attrs?.note === "keep",
    "Confirm upsert keeps attrs",
  );
  assert(
    delta.baselines?.length === 1 &&
      delta.baselines[0]!.existed === true &&
      delta.baselines[0]!.outputs?.to === "OLD" &&
      delta.baselines[0]!.attrs?.note === "keep",
    "Confirm baseline freezes prior To+attrs",
  );
}

// Source metadata-only map: refuse Confirm without WH prior; with prior → existed:true.
{
  const sourceMap = {
    id: "map_src",
    name: "Src",
    editable_columns: ["note"],
    entries: [] as Array<{
      from: string;
      to: string;
      attrs?: Record<string, string>;
    }>,
    storage: {
      kind: "source" as const,
      connection_id: "c",
      schema: "s",
      table: "t",
    },
  };
  const srcFrozen = stageFrozenRemapChanges(
    {
      check_id: check.id,
      map_id: sourceMap.id,
      expected_map_revision: keyMapRevision(sourceMap as never),
      expected_input_revisions: [],
      changes: [],
      previewed_at: "t",
    },
    ["x"],
    ["NEW"],
  );
  const noPrior = confirmFrozenCheckRemap({
    frozen: srcFrozen,
    workspace: {
      queries: [joinQuery],
      focus_query_id: "q_host",
      key_maps: [sourceMap as never],
    },
    checks: [check],
  });
  assert(noPrior.ok === false, "source Confirm refuses without WH prior");

  const whRows = [
    { from_parts: ["x"], output_values: ["OLD"], attrs: { note: "wh-note"  } },
  ];
  const withPrior = confirmFrozenCheckRemap({
    frozen: srcFrozen,
    workspace: {
      queries: [joinQuery],
      focus_query_id: "q_host",
      key_maps: [sourceMap as never],
    },
    checks: [check],
    priorEntries: whRows as never,
  });
  assert(withPrior.ok === true, "source Confirm with WH prior");
  if (withPrior.ok) {
    assert(
      withPrior.dirtyDelta.baselines?.[0]?.existed === true &&
        withPrior.dirtyDelta.baselines?.[0]?.outputs?.to === "OLD" &&
        withPrior.dirtyDelta.baselines?.[0]?.attrs?.note === "wh-note",
      "WH baseline existed:true + attrs",
    );
    assert(
      withPrior.dirtyDelta.upserts[0]?.attrs?.note === "wh-note",
      "upsert preserves WH attrs",
    );
    // Empty workspace.entries must not invent existed:false for known WH row.
    let threw = false;
    try {
      dirtyDeltaFromFrozenRemap(
        sourceMap as never,
        srcFrozen.changes,
        { ...sourceMap, entries: [{ from_parts: ["x"], output_values: ["NEW"] }] } as never,
      );
    } catch {
      threw = true;
    }
    assert(threw, "source dirtyDelta without priorEntries throws");
  }
}

// Unrelated editor draft B blocks Confirm of frozen A.
{
  const blocked = unrelatedDraftBlocksConfirm({
    frozenFroms: ["A"],
    dirtyDelta: {
      upserts: [{ from_parts: ["B"], output_values: ["2"] }],
      deleted: [],
    },
  });
  assert(blocked != null && blocked.includes("B"), `block unrelated: ${blocked}`);

  const sameKeyOk = unrelatedDraftBlocksConfirm({
    frozenFroms: ["A"],
    dirtyDelta: {
      upserts: [{ from_parts: ["A"], output_values: ["draft"] }],
      deleted: [],
    },
  });
  assert(sameKeyOk == null, "same From draft allowed (Confirm overwrites)");

  const refuseConfirm = confirmFrozenCheckRemap({
    frozen,
    workspace: project.workspace,
    checks: [check],
    openTabDirty: {
      upserts: [{ from_parts: ["other"], output_values: ["z"] }],
      deleted: [],
    },
  });
  assert(refuseConfirm.ok === false, "Confirm refuses unrelated dirty");
}

// Post-await Confirm context: project / freeze / binding / revision must still match.
{
  const fp = frozenRemapFingerprint(frozen);
  assert(
    frozenRemapFingerprint({ ...frozen, changes: [...frozen.changes] }) === fp,
    "fingerprint stable on clone",
  );
  assert(
    frozenRemapFingerprint({
      ...frozen,
      changes: [{ from: "x", to: "OTHER" }],
    }) !== fp,
    "fingerprint moves when changes move",
  );

  const binding = keyMapBindingFingerprint(map as never);
  assert(
    confirmContextStillValid({
      frozenAtStart: frozen,
      liveFrozen: frozen,
      projectIdAtStart: project.id,
      liveProjectId: project.id,
      bindingAtStart: binding,
      liveMap: map as never,
      bindingOf: keyMapBindingFingerprint,
    }) == null,
    "same context ok",
  );
  assert(
    confirmContextStillValid({
      frozenAtStart: frozen,
      liveFrozen: frozen,
      projectIdAtStart: project.id,
      liveProjectId: "other-project",
      bindingAtStart: binding,
      liveMap: map as never,
      bindingOf: keyMapBindingFingerprint,
    }) != null,
    "project switch refused",
  );
  assert(
    confirmContextStillValid({
      frozenAtStart: frozen,
      liveFrozen: null,
      projectIdAtStart: project.id,
      liveProjectId: project.id,
      bindingAtStart: binding,
      liveMap: map as never,
      bindingOf: keyMapBindingFingerprint,
    }) != null,
    "cleared freeze refused",
  );
  assert(
    confirmContextStillValid({
      frozenAtStart: frozen,
      liveFrozen: { ...frozen, changes: [{ from: "x", to: "Z" }] },
      projectIdAtStart: project.id,
      liveProjectId: project.id,
      bindingAtStart: binding,
      liveMap: map as never,
      bindingOf: keyMapBindingFingerprint,
    }) != null,
    "mutated freeze refused",
  );
  const rebound = {
    ...map,
    storage: {
      kind: "source" as const,
      connection_id: "c2",
      schema: "s",
      table: "t2",
    },
  };
  assert(
    confirmContextStillValid({
      frozenAtStart: frozen,
      liveFrozen: frozen,
      projectIdAtStart: project.id,
      liveProjectId: project.id,
      bindingAtStart: binding,
      liveMap: rebound as never,
      bindingOf: keyMapBindingFingerprint,
    }) != null,
    "binding change refused",
  );
}

// Incomplete top-N CheckRun: store flags; do not invent cell Δ zeros.
{
  const incomplete = recordCheckRun({
    project,
    check,
    cells: [
      {
        sourceFamily: "A",
        targetFamily: "B",
        signal: "mismatch",
        positions: 100,
        revenue: 1,
        samples: ["x"],
      },
    ],
    totalPositions: 10000,
    cellsIncomplete: true,
    groupCount: 200,
    coveredPositions: 100,
    unmappedPositions: 2500,
  });
  assert(incomplete.run.cells_incomplete === true, "incomplete flag");
  assert(incomplete.run.group_count === 200, "group_count");
  assert(incomplete.run.unmapped_positions === 2500, "full unmapped");
  assert(
    incomplete.run.comparability.kind === "limited",
    "incomplete ⇒ limited comparability",
  );
  assert(
    incomplete.deltaNote.includes("top 1/200"),
    `trunc note: ${incomplete.deltaNote}`,
  );

  const nextIncomplete = recordCheckRun({
    project: {
      ...project,
      mapping_check_runs: incomplete.mapping_check_runs,
    },
    check,
    cells: [
      {
        sourceFamily: "Z",
        targetFamily: "Q",
        signal: "mismatch",
        positions: 50,
        revenue: 1,
        samples: ["z"],
      },
    ],
    totalPositions: 10000,
    cellsIncomplete: true,
    groupCount: 200,
    coveredPositions: 50,
    unmappedPositions: 2400,
  });
  assert(
    !nextIncomplete.deltaNote.includes("groups ") ||
      nextIncomplete.deltaNote.includes("top "),
    `no fake cell Δ across truncated runs: ${nextIncomplete.deltaNote}`,
  );
}

{
  // Full matrices: disappearance / appearance are real zeros.
  const note = summarizeCellDeltas(
    [{ row: "A", column: "B", signal: "mismatch", positions: 100 }],
    [{ row: "A", column: "A", signal: "aligned", positions: 100 }],
  );
  assert(
    note != null &&
      note.includes("mismatch") &&
      note.includes("aligned") &&
      (note.includes("100→0") || note.includes("0→100")),
    `full matrix appear/disappear: ${note}`,
  );
}

// Ambiguous multi-Join host without joinStepIndex is refused.
{
  const multiJoin: QueryDef = {
    id: "q_multi",
    name: "multi",
    steps: [
      {
        type: "ApplyKeyMap",
        payload: {
          map_id: "map_actual",
          columns: ["sku"],
          entries: [],
        },
      },
      {
        type: "Join",
        payload: {
          right_query_id: "q_r1",
          join_type: "left",
          left_on: ["sku"],
          right_on: ["id"],
        },
      },
      {
        type: "ApplyKeyMap",
        payload: {
          map_id: "map_actual",
          columns: ["sku2"],
          entries: [],
        },
      },
      {
        type: "Join",
        payload: {
          right_query_id: "q_r2",
          join_type: "left",
          left_on: ["sku2"],
          right_on: ["id"],
        },
      },
    ],
  };
  // Wire map_actual onto both Joins via column match (sku / sku2 need Apply on those cols).
  // findApplyKeyMapIdForJoin uses left_on[0] — first Join sees Apply sku; second sees Apply sku2.
  const hosts = findJoinHostsForMap([multiJoin], "map_actual");
  assert(hosts.length === 2, `two join hosts, got ${hosts.length}`);
  const ambiguous = createMappingCheck({
    checks: [],
    keyMaps: [map as never],
    queries: [multiJoin],
    mapId: "map_actual",
    hostQueryId: "q_multi",
    leftAttr: "sku",
    rightAttr: "id",
  });
  assert(ambiguous.ok === false, "refuse multi-Join without joinStepIndex");
  const explicit = createMappingCheck({
    checks: [],
    keyMaps: [map as never],
    queries: [multiJoin],
    mapId: "map_actual",
    hostQueryId: "q_multi",
    joinStepIndex: hosts[1]!.joinStepIndex,
    leftAttr: "sku2",
    rightAttr: "id",
  });
  assert(explicit.ok === true, "ok with explicit joinStepIndex");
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
