import { useEffect, useRef, useState } from "react";
import type { ConnectionDef, SourceDef, Workspace } from "../types/pipeline";
import { joinKeyFuzzySuggest, type JoinKeyFuzzySuggest, type ProjectRefContext } from "../lib/bridge";
import { findTupleSource, tupleCell, tupleCounts, type TupleParts } from "../lib/joinLensTuple";
import { confirmTupleMapping, type LensTupleMapping } from "../lib/joinLensConfirm";

const CACHE_LIMIT = 16;
const TOP_K = 8;

/** Read-only, single-source inspection. No decisions, LLM, or Mapping authority. */
export function JoinLensCandidates({ active, sourceParts, workspace, hostQueryId, joinStepIndex,
  leftOn, rightOn, connections, sources, projectRef, projectIdentity, sessionContext,
  selectedMapping, onSelectCandidate, onSaveCandidate,
}: {
  active: boolean; sourceParts: TupleParts | null; workspace: Workspace; hostQueryId: string;
  joinStepIndex: number; leftOn: string[]; rightOn: string[]; connections: ConnectionDef[];
  sources: SourceDef[]; projectRef?: ProjectRefContext; projectIdentity: string;
  sessionContext: string;
  selectedMapping?: LensTupleMapping | null;
  onSelectCandidate?: (mapping: LensTupleMapping) => void;
  onSaveCandidate?: () => void;
}) {
  // Definition fingerprints stay local (connections may contain secrets). Never persist/log.
  const context = JSON.stringify({ workspace, hostQueryId, joinStepIndex, leftOn, rightOn,
    connections, sources, projectRef, projectIdentity, sessionContext });
  const selection = JSON.stringify(sourceParts);
  const owner = JSON.stringify([context, selection, active]);
  const live = useRef({ owner, context, generation: 0 });
  const cache = useRef(new Map<string, JoinKeyFuzzySuggest>());
  if (live.current.owner !== owner) {
    if (live.current.context !== context) cache.current.clear();
    live.current = { owner, context, generation: live.current.generation + 1 };
  }
  const [state, setState] = useState<{ owner: string; generation?: number; loading?: boolean; error?: string }>({ owner });
  const [revision, setRevision] = useState(0);
  // Exactly one automatic acquisition per source tuple + Join revision.
  // Manual Find candidates remains available to retry an error or refresh.
  const autoRequestedFor = useRef("");
  const valid = !!sourceParts && leftOn.length >= 1 && leftOn.length <= 5 &&
    sourceParts.length === leftOn.length && rightOn.length === leftOn.length;
  const report = cache.current.get(selection);
  const tuple = report?.tuple_report;
  const source = tuple && sourceParts ? findTupleSource(tuple, sourceParts) : undefined;
  const ownsState = state.owner === owner && state.generation === live.current.generation;
  const loading = ownsState && !!state.loading;
  const error = ownsState ? state.error : undefined;

  async function find() {
    if (!active || !valid || !sourceParts || loading) return;
    const token = ++live.current.generation;
    const owned = () => live.current.owner === owner && live.current.generation === token;
    setState({ owner, generation: token, loading: true });
    try {
      // Host's Analysis queue supersedes pending work. Retry only that
      // scheduling condition, never an actual query or validation failure.
      let r: Awaited<ReturnType<typeof joinKeyFuzzySuggest>> | null = null;
      for (let attempt = 0; attempt < 4 && owned(); attempt++) {
        try {
          r = await joinKeyFuzzySuggest(workspace, hostQueryId, joinStepIndex, connections,
            sources, null, null, projectRef, { source_parts: sourceParts });
          break;
        } catch (e) {
          if (!owned()) return;
          if (!String(e).includes("Preview superseded.") || attempt === 3) throw e;
          await new Promise<void>(resolve => window.setTimeout(resolve, 100 * (attempt + 1)));
        }
      }
      if (!owned() || !r) return;
      if (!r.tuple_report) throw new Error("Full-tuple candidates are unavailable from this Host.");
      if (r.host_query_id !== hostQueryId || r.join_step_index !== joinStepIndex ||
        JSON.stringify(r.tuple_report.left_on) !== JSON.stringify(leftOn) ||
        JSON.stringify(r.tuple_report.right_on) !== JSON.stringify(rightOn)) {
        throw new Error("Candidate context changed. Find candidates again.");
      }
      const focused = findTupleSource(r.tuple_report, sourceParts);
      if (focused?.candidates.some((c) => !Number.isInteger(c.right_index) || c.right_index < 0 ||
        r.tuple_report!.right_universe[c.right_index]?.parts.length !== rightOn.length ||
        c.field_scores.length !== leftOn.length)) throw new Error("Incomplete candidate tuple evidence from Host.");
      cache.current.delete(selection);
      cache.current.set(selection, r);
      while (cache.current.size > CACHE_LIMIT) cache.current.delete(cache.current.keys().next().value!);
      setState({ owner, generation: token });
      setRevision((v) => v + 1);
    } catch (e) {
      if (owned()) setState({ owner, generation: token, error: String(e) });
    }
  }

  useEffect(() => {
    if (active && report) {
      cache.current.delete(selection);
      cache.current.set(selection, report); // LRU touch, not FIFO.
    }
    // Selecting LEFT immediately starts retrieval for that complete tuple.
    // Ownership, a per-context gate, and cached reports prevent render loops.
    let timer: ReturnType<typeof setTimeout> | null = null;
    if (active && valid && !report && autoRequestedFor.current !== owner) {
      autoRequestedFor.current = owner;
      // A short debounce avoids sending expensive Host requests for every
      // intermediate focused key while navigating the result table.
      timer = window.setTimeout(() => {
        if (live.current.owner === owner) void find();
      }, 180);
    }
    // Value ownership above includes all request dependencies.
    return () => { if (timer != null) window.clearTimeout(timer); };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [owner, revision]);
  useEffect(() => () => { live.current.generation++; }, []);

  if (!active) return null;
  const candidates = [...(source?.candidates ?? [])].sort((a, b) =>
    (b.score ?? -Infinity) - (a.score ?? -Infinity) || a.right_index - b.right_index).slice(0, TOP_K);
  const incomplete = !!tuple && (tuple.left_truncated || tuple.right_truncated ||
    tuple.right_universe.length < tuple.right_distinct_total || !source ||
    source.candidates.length < tuple.right_universe.length);
  const chosen = selectedMapping && sourceParts &&
    JSON.stringify(selectedMapping.fromParts) === JSON.stringify(sourceParts) &&
    JSON.stringify(selectedMapping.leftOn) === JSON.stringify(leftOn) &&
    JSON.stringify(selectedMapping.rightOn) === JSON.stringify(rightOn)
      ? selectedMapping : null;
  return <section data-testid="join-lens-candidates" aria-label="Right candidates"
    className="min-h-0 flex-1 overflow-auto p-1.5 text-[11px] text-slate-300">
    {/* LEFT is identified in the fixed panel header already. Keep only a tiny
        search/coverage indicator above candidates; details belong below them. */}
    <div className="mb-1.5 flex items-center justify-between gap-1">
      <span role="status" className="min-w-0 truncate text-slate-400">
        {!sourceParts ? "Choose a LEFT key" : loading ? "Finding candidates…" :
          error ? "Candidate lookup failed" : tuple ?
            `${candidates.length} suggested RIGHT keys${incomplete ? " · partial" : ""}` :
            "Finding candidates automatically"}
      </span>
      <button type="button" title="Refresh suggestions" aria-label="Refresh suggestions"
        disabled={!valid || loading} onClick={() => void find()}
        className="shrink-0 rounded border border-slate-700 px-1.5 py-0.5 text-teal-200 disabled:opacity-40">↻</button>
    </div>
    {error && <p role="alert" className="mb-1 rounded bg-rose-950/40 p-1 text-rose-300">{error}</p>}
    {report?.disabled_reason && <p role="alert">{report.disabled_reason}</p>}
    {chosen && <div className="mb-1.5 flex flex-wrap items-center gap-1 rounded border border-amber-600/70 bg-amber-950/30 p-1.5"
      data-testid="join-lens-candidate-draft">
      <span className="min-w-0 flex-1 break-all font-mono text-amber-100" title="Proposed RIGHT tuple · not saved">
        → {chosen.outputValues.map(tupleCell).join(" · ")} <span className="text-amber-200/70">· not saved</span>
      </span>
      <button type="button" onClick={onSaveCandidate} disabled={!onSaveCandidate}
        className="rounded border border-amber-500 bg-amber-500/20 px-2 py-1 text-amber-50 disabled:opacity-40">
        Save mapping…
      </button>
    </div>}
    {tuple && <>
      {!source && <p role="alert">This exact source tuple is unavailable in the current Host result.</p>}
      {source && !candidates.length && <p>No candidates returned for this tuple.</p>}
      <ol className="space-y-1.5">{candidates.map((c) => {
        const target = tuple.right_universe[c.right_index]!;
        const validation = sourceParts
          ? confirmTupleMapping(leftOn, rightOn, sourceParts, target.parts)
          : { error: "No LEFT tuple" };
        const selected = !!chosen && JSON.stringify(chosen.outputValues) === JSON.stringify(target.parts);
        return <li key={c.right_index} data-testid="right-candidate"
          className={`rounded border p-1.5 ${selected ? "border-amber-500 bg-amber-950/20" : "border-slate-700"}`}>
          <div className="flex items-start justify-between gap-1">
            <dl className="min-w-0 flex-1">{target.parts.map((v, i) =>
              <div key={i} className="break-all">
                <dt className="inline text-slate-500">{tuple.right_on[i]}: </dt>
                <dd className="inline font-mono text-slate-100">{tupleCell(v)}</dd>
              </div>)}</dl>
            <button type="button" data-testid="join-lens-select-candidate"
              aria-pressed={selected} disabled={!onSelectCandidate || "error" in validation}
              title={"error" in validation ? validation.error : "Select this complete RIGHT tuple as a draft"}
              onClick={() => { if (!("error" in validation)) onSelectCandidate?.(validation); }}
              className={`shrink-0 rounded border px-1.5 py-1 disabled:opacity-40 ${
                selected ? "border-amber-500 text-amber-100" : "border-teal-600 text-teal-100"}`}>
              {selected ? "Selected" : "Select"}
            </button>
          </div>
          <div className="mt-1 text-[10px] text-slate-400">
            Mean score: {c.score == null ? "unknown" : c.score.toFixed(3)} · {tupleCounts(target)}
          </div>
          <details className="mt-0.5">
            <summary className="cursor-pointer text-[10px] text-teal-200">Field differences / scores</summary>
            {sourceParts!.map((v, i) =>
              <div key={i} className="my-1 break-all border-t border-slate-800">
                <p>{leftOn[i]} → {rightOn[i]}</p>
                <p className="font-mono">{tupleCell(v)} → {tupleCell(target.parts[i]!)}</p>
                <p>{v === target.parts[i] ? "Same" : "Changed"} · score {c.field_scores[i] == null ? "unknown" : c.field_scores[i]!.toFixed(3)}</p>
              </div>)}
          </details>
        </li>;
      })}</ol>
      <details className="mt-2 border-t border-slate-800 pt-1 text-[10px] text-slate-400">
        <summary className="cursor-pointer text-slate-400">Coverage &amp; diagnostics</summary>
        <p data-testid="candidate-coverage">Right coverage: {tuple.right_universe.length} / {tuple.right_distinct_total} distinct tuples · {tuple.right_occurrences_total} rows.
          Showing {candidates.length} / {source?.candidates.length ?? 0} returned competitors.
          Source: {source ? tupleCounts(source.source) : "unavailable"}.</p>
        <p className={incomplete ? "text-amber-200" : "text-slate-400"}>
          {incomplete ? `Incomplete / bounded coverage (Host cap ${tuple.tuple_cap}); no dataset-wide best-match guarantee.`
            : "Complete retrieved tuple coverage; Top-K display only, not an accepted match."}
          {" "}External data changes in place are not detected; cached results are session-local.
        </p>
        {sourceParts && <dl data-testid="candidate-source">{sourceParts.map((v, i) =>
          <div key={i}><dt className="inline">{leftOn[i]}: </dt><dd className="inline font-mono">{tupleCell(v)}</dd></div>)}</dl>}
      </details>
    </>}
    {!tuple && sourceParts && <div className="text-slate-500">
      {!valid ? "Candidate inspection supports 1–5 ordered JOIN key pairs." : "Candidate search starts automatically; use ↻ to retry."}
    </div>}
  </section>;
}
