/** Semantic Matching uses the library's CompiledPlan; it does not translate
 * DWHQuery physical comparison roles into invented semantic dimensions.
 * Dataset acquisition and publication remain Host-owned. */
import { useEffect, useState } from "react";
import type { Workspace, ConnectionDef, SourceDef } from "../../types/pipeline";
import type { DatasetMatchingRequest } from "../../lib/bridge";
import type { ProjectRefContext } from "../../lib/bridge";
import {
  matchingSemanticPrepare, matchingSemanticLeftPage, matchingSemanticCandidates,
  matchingSemanticVerify, matchingSemanticDecide, matchingSemanticFinalize,
  matchingSemanticCheckpoint, matchingSemanticRestore, matchingSemanticDrop,
  matchingSemanticListCheckpoints, matchingSemanticDiscardCheckpoint,
} from "../../lib/bridge";
import type { SemanticRunReceipt, SemanticCandidatePage, SemanticVerification } from "@dwhforge/contracts";

type Props = {
  workspace: Workspace;
  connections: ConnectionDef[];
  sources: SourceDef[];
  projectRef: ProjectRefContext;
  request: DatasetMatchingRequest;
  mapId: string;
  onSaveMapping?: (args: { runId: string; targetMapId: string | null; newMapName: string | null;
    plan: DatasetMatchingRequest["plan"] }) => Promise<{ mapId: string; mapName: string; count: number; destination: string; message: string }>;
  onPublishSource?: (runId: string, mapId: string, maxBatches: number) => Promise<unknown>;
};

const action = "rounded border border-slate-700 px-2 py-1 text-xs hover:bg-slate-800 disabled:opacity-40";
const field = "w-full rounded border border-slate-700 bg-slate-950 px-2 py-1 font-mono text-xs";
function problem(err: unknown) { return err instanceof Error ? err.message : String(err); }
export function SemanticMatchingReview({ workspace, connections, sources, projectRef, request,
  mapId, onSaveMapping, onPublishSource }: Props) {
  const [expanded, setExpanded] = useState(false);
  const [compiledText, setCompiledText] = useState("");
  const [approvedText, setApprovedText] = useState("");
  const [run, setRun] = useState<SemanticRunReceipt | null>(null);
  const [page, setPage] = useState(0);
  const [leftIds, setLeftIds] = useState<string[]>([]);
  const [leftTotal, setLeftTotal] = useState(0);
  const [reviewed, setReviewed] = useState(0);
  const [selected, setSelected] = useState<string | null>(null);
  const [candidates, setCandidates] = useState<SemanticCandidatePage | null>(null);
  const [verified, setVerified] = useState<SemanticVerification | null>(null);
  const [overrideReason, setOverrideReason] = useState("");
  const [manualRightId, setManualRightId] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [finished, setFinished] = useState<string | null>(null);
  const [checkpointSlot, setCheckpointSlot] = useState("semantic_review");
  const [savedMapId, setSavedMapId] = useState("");
  const [checkpointRevision, setCheckpointRevision] = useState<string | null>(null);
  const [savedSlots, setSavedSlots] = useState<Array<{slot:string;reviewed:number;leftTotal:number;checkpointRevision:string}>>([]);
  async function reloadSaved() {
    if (!projectRef.projectFile) return;
    setSavedSlots(await matchingSemanticListCheckpoints(projectRef));
  }
  useEffect(() => {void reloadSaved().catch(()=>undefined);},[projectRef.projectFile,projectRef.projectUid]);
  // A newly-mounted view must not silently destroy a different Host-owned run.
  // Discard is explicit, while session shutdown frees the DbSession registry.
  useEffect(() => { if (run) { setError(""); setNotice(""); } }, [run?.runId]);

  async function refresh(receipt: SemanticRunReceipt, next = page) {
    const response = await matchingSemanticLeftPage({
      runId: receipt.runId, evidenceRevision: receipt.evidenceRevision, page: next, pageSize: 50,
    });
    setLeftIds(response.ids); setLeftTotal(response.total); setReviewed(response.reviewed); setPage(next);
  }
  async function prepare() {
    if (busy || run) return;
    setBusy(true); setError("");
    try {
      const compiledPlan: unknown = JSON.parse(compiledText);
      const approvedContext: unknown = JSON.parse(approvedText);
      const next = await matchingSemanticPrepare(workspace, connections, sources, projectRef, request,
        compiledPlan, approvedContext);
      setRun(next); setFinished(null); setSavedMapId("");setCheckpointRevision(null);
      await refresh(next, 0);
      setNotice(`Prepared ${next.rightTotal} RIGHT and ${next.leftTotal} LEFT identities. Retrieval is approximate.`);
    } catch (err) { setError(problem(err)); }
    finally { setBusy(false); }
  }
  async function chooseLeft(id: string) {
    if (!run || busy) return;
    const receipt = run;
    setSelected(id); setCandidates(null); setVerified(null); setError("");
    setBusy(true);
    try {
      const found=await matchingSemanticCandidates({runId:receipt.runId,leftId:id,
        evidenceRevision:receipt.evidenceRevision,topK:30});
      if (run?.runId===receipt.runId) setCandidates(found);
    } catch(err) {setError(problem(err));}
    finally {setBusy(false);}
  }
  async function verify(rightId:string) {
    if (!run || !selected || busy) return;
    setBusy(true); setError("");
    try {
      const proof=await matchingSemanticVerify({runId:run.runId,leftId:selected,
        rightId,evidenceRevision:run.evidenceRevision});
      setVerified(proof);
    } catch(err) {setError(problem(err));}
    finally {setBusy(false);}
  }
  async function decide(kind:"confirm"|"reject"|"defer"|"no_target"|"clear") {
    if(!run || !selected || busy) return;
    if(kind==="confirm" && !verified) {setError("Verify the selected RIGHT before confirming.");return;}
    setBusy(true); setError("");
    try {
      await matchingSemanticDecide({verification:{runId:run.runId,leftId:selected,
        rightId:kind==="confirm"?verified!.rightId:"",evidenceRevision:run.evidenceRevision},
        action:kind,overrideReason:overrideReason.trim()||undefined});
      await refresh(run);
      setNotice(`Review saved for LEFT ${selected}`);
    } catch(err) {setError(problem(err));}
    finally {setBusy(false);}
  }
  async function checkpoint() {
    if(!run || busy) return;
    setBusy(true); setError("");
    try {
      const revision=await matchingSemanticCheckpoint(projectRef,checkpointSlot,run,checkpointRevision??undefined);
      setCheckpointRevision(revision);await reloadSaved();
      setNotice("Snapshot and review decisions saved. RIGHT index will be rebuilt on restore.");
    } catch(err) {setError(problem(err));}
    finally {setBusy(false);}
  }
  async function restore() {
    if(run || busy) return;
    setBusy(true); setError("");
    try {
      const next=await matchingSemanticRestore(projectRef,checkpointSlot);
      setRun(next);setCheckpointRevision(next.checkpointRevision??null);setFinished(null);await refresh(next,0);
    } catch(err) {setError(problem(err));}
    finally {setBusy(false);}
  }
  async function discardCheckpoint() {
    if(!checkpointRevision || busy || !window.confirm("Delete the saved semantic checkpoint permanently?"))return;
    setBusy(true);setError("");
    try{
      await matchingSemanticDiscardCheckpoint(projectRef,checkpointSlot,checkpointRevision);
      setCheckpointRevision(null);await reloadSaved();setNotice("Saved semantic checkpoint deleted.");
    }catch(err){setError(problem(err));}finally{setBusy(false);}
  }
  async function discard() {
    if(!run || busy || !window.confirm("Discard this semantic run and its unsaved review?"))return;
    setBusy(true); setError("");
    try {
      if (checkpointRevision) {
        await matchingSemanticDiscardCheckpoint(projectRef,checkpointSlot,checkpointRevision);
        setCheckpointRevision(null);
      }
      await matchingSemanticDrop(run);
      await reloadSaved();
      setRun(null);setSelected(null);setCandidates(null);setVerified(null);setFinished(null);
      setNotice("Run and its saved checkpoint were discarded.");
    } catch(err) {setError(problem(err));}
    finally {setBusy(false);}
  }
  async function finalizeReview() {
    if(!run || busy || reviewed!==leftTotal)return;
    setBusy(true);setError("");
    try{
      const receipt=await matchingSemanticFinalize(run);
      setFinished(receipt.runId);
      setNotice("Semantic review finalized. Mapping is ready for guarded Save or source Publication.");
    }catch(err){setError(problem(err));}finally{setBusy(false);}
  }
  async function saveMapping() {
    if(!run || busy || !onSaveMapping || reviewed!==leftTotal)return;
    setBusy(true);setError("");
    try {
      // The Host rejects incomplete or deferred review and verifies every
      // confirmed RIGHT against the immutable library plan before staging.
      const receipt=await matchingSemanticFinalize(run);
      setFinished(receipt.runId);
      const persisted=await onSaveMapping({runId:receipt.runId,targetMapId:mapId||null,
        newMapName:mapId?null:"Semantic Matching",plan:request.plan});
      setSavedMapId(persisted.mapId);
      setNotice(`Mapping saved: ${persisted.mapName}, ${persisted.count} relations.`);
    }catch(err){setError(problem(err));}
    finally{setBusy(false);}
  }
  async function publish() {
    if(!finished || !(savedMapId||mapId) || !onPublishSource || busy)return;
    setBusy(true);setError("");
    try{await onPublishSource(finished,savedMapId||mapId,25);setNotice("Source Mapping publication completed or advanced.");}
    catch(err){setError(problem(err));}finally{setBusy(false);}
  }
  return <section className="my-3 rounded border border-slate-700 p-3 text-xs">
    <button className={action} onClick={()=>setExpanded(!expanded)}>
      {expanded?"Hide":"Open"} semantic Matching (dwhforge/matching)
    </button>
    {expanded && <div className="mt-3 space-y-2">
      <p>Semantic plan and approved context are library-owned JSON documents. Retrieval is approximate Top-K; the library's decision is a separate field. An RRF score is not a match probability.</p>
      {!run && <div className="grid gap-2 md:grid-cols-2">
        <label>CompiledPlan (JSON)<textarea rows={7} className={field} value={compiledText}
          onChange={e=>setCompiledText(e.target.value)}/></label>
        <label>Approved MatchingContext (JSON)<textarea rows={7} className={field} value={approvedText}
          onChange={e=>setApprovedText(e.target.value)}/></label>
        <button className={action} disabled={busy||!compiledText||!approvedText} onClick={()=>void prepare()}>Prepare full RIGHT index</button>
        <label>Saved checkpoint
          <select className={field} value={checkpointSlot} onChange={e=>setCheckpointSlot(e.target.value)}>
            <option value={checkpointSlot}>{checkpointSlot}</option>
            {savedSlots.filter(x=>x.slot!==checkpointSlot).map(x=><option value={x.slot} key={x.slot}>{x.slot} ({x.reviewed}/{x.leftTotal})</option>)}
          </select>
        </label>
        <button className={action} disabled={busy||!projectRef.projectFile} onClick={()=>void restore()}>Restore saved run</button>
      </div>}
      {run && <>
        <p>Run {run.runId} · LEFT {leftTotal} · RIGHT {run.rightTotal} · reviewed {reviewed}/{leftTotal} · {run.retrievalPolicy}</p>
        <div className="flex flex-wrap gap-2">
          <button className={action} disabled={busy||page===0} onClick={()=>void refresh(run,page-1)}>Previous LEFT</button>
          <button className={action} disabled={busy||(page+1)*50>=leftTotal} onClick={()=>void refresh(run,page+1)}>Next LEFT</button>
          <button className={action} disabled={busy||!projectRef.projectFile} onClick={()=>void checkpoint()}>Save progress</button>
          <button className={action} disabled={busy||!checkpointRevision} onClick={()=>void discardCheckpoint()}>Delete checkpoint</button>
          <button className={action} disabled={busy} onClick={()=>void discard()}>Discard run</button>
          <button className={action} disabled={busy||reviewed!==leftTotal} onClick={()=>void finalizeReview()}>Finalize review</button>
          <button className={action} disabled={busy||reviewed!==leftTotal||!onSaveMapping} onClick={()=>void saveMapping()}>Save confirmed Mapping</button>
          {finished&&(savedMapId||mapId)&&onPublishSource&&<button className={action} disabled={busy} onClick={()=>void publish()}>Publish source</button>}
        </div>
        <label>Checkpoint slot<input className={field} value={checkpointSlot} onChange={e=>setCheckpointSlot(e.target.value)}/></label>
        <div className="grid gap-2 md:grid-cols-2">
          <div className="max-h-60 overflow-auto border border-slate-700 p-1">
            {leftIds.map(id=><button key={id} className={`block w-full truncate text-left ${action}`} title={id} disabled={busy}
              onClick={()=>void chooseLeft(id)}>{id}</button>)}
          </div>
          <div className="max-h-80 overflow-auto border border-slate-700 p-1">
            {selected&&<div>LEFT: {selected}</div>}
            {candidates?.candidates.map(c=><button key={c.rightId} className={`block w-full text-left ${action}`} disabled={busy}
              onClick={()=>void verify(c.rightId)} title={JSON.stringify(c.evidence)}>
              RIGHT: {c.rightId} · {c.decision} · retrieval {c.retrievalScore.toPrecision(4)} (RRF)
            </button>)}
            {selected&&<div className="flex gap-2">
              <input aria-label="Exact RIGHT identity outside Top-K" className={field}
                placeholder='Exact RIGHT ID (e.g. ["TGT"])' value={manualRightId}
                onChange={e=>setManualRightId(e.target.value)}/>
              <button className={action} disabled={busy||!manualRightId.trim()}
                onClick={()=>void verify(manualRightId)}>Verify by ID</button>
            </div>}
            {verified&&<p>Verified {verified.rightId}: {verified.decision} · {verified.relation}</p>}
            {selected&&<>
              <label>Override reason (required for policy Review/Reject)<input className={field} value={overrideReason} onChange={e=>setOverrideReason(e.target.value)}/></label>
              <div className="flex flex-wrap gap-2">
                <button className={action} disabled={busy||!verified} onClick={()=>void decide("confirm")}>Confirm verified</button>
                <button className={action} disabled={busy} onClick={()=>void decide("no_target")}>No target</button>
                <button className={action} disabled={busy} onClick={()=>void decide("reject")}>Reject</button>
                <button className={action} disabled={busy} onClick={()=>void decide("defer")}>Defer</button>
                <button className={action} disabled={busy} onClick={()=>void decide("clear")}>Undo</button>
              </div>
            </>}
          </div>
        </div>
      </>}
      {notice&&<p className="text-teal-300">{notice}</p>}
      {error&&<p className="text-red-400">{error}</p>}
    </div>}
  </section>;
}
