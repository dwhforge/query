/**
 * Transition matrix for KeyMapEditStore.
 * Run: npx tsx src/lib/keyMapEditStore.test.ts
 */
import { KeyMapEditStore, type PageSlot } from "./keyMapEditStore";

function assert(cond: unknown, msg: string): asserts cond {
  if (!cond) throw new Error(msg);
}

function loadA(store: KeyMapEditStore): PageSlot {
  store.setSchema({ arity: 1, editable: ["note"] });
  const page = store.adoptPage(
    [{ from_parts: ["A"], output_values: ["X"], attrs: { note: "n1" } }],
    [],
  );
  assert(page.length === 1, "page has A");
  return page[0]!;
}

function summarize(store: KeyMapEditStore) {
  const d = store.toDelta();
  if (!d) return { upserts: [], deletes: [] as string[], baselines: [] as string[] };
  return {
    upserts: d.upserts.map((e) => `${e.from_parts?.[0] ?? ""}→${e.output_values?.[0] ?? ""}`).sort(),
    deletes: (d.deleted ?? [])
      .map((p) => [...p.fromParts, ...(p.validFrom ? [`@${p.validFrom}`] : [])].join("|"))
      .sort(),
    baselines: (d.baselines ?? []).map(
      (b) =>
        `${b.existed ? "WH" : "NEW"}:${b.fromParts.join("|")}:to=${b.outputs?.to ?? Object.values(b.outputs ?? {})[0] ?? ""}:note=${String(b.attrs?.note)}`,
    ),
  };
}

// --- insert fill → clear From → delete ---
{
  const store = new KeyMapEditStore();
  store.setSchema({ arity: 1, editable: [] });
  const id = store.addRow({ from_parts: [""], output_values: [""] });
  store.updateDraft(id, { from_parts: ["A"], output_values: ["B"] });
  assert(summarize(store).upserts[0] === "A→B", "insert upsert");
  store.updateDraft(id, { from_parts: [""], output_values: ["B"] }); // clear From
  assert(store.toDelta() === null, "invalid draft omitted from delta");
  store.deleteRow(id);
  assert(store.isEmpty(), "delete new row removes store entry");
}

// --- loaded: edit To → clear From → delete ⇒ DELETE A, no upsert ---
{
  const store = new KeyMapEditStore();
  const slot = loadA(store);
  store.updateDraft(slot.id, { output_values: ["Y"] }, slot.loaded);
  store.updateDraft(slot.id, { from_parts: [""], output_values: ["Y"] }, slot.loaded);
  store.deleteRow(slot.id, slot.loaded);
  const s = summarize(store);
  assert(s.upserts.length === 0, "no upsert");
  assert(s.deletes[0] === "A", "deletes A");
  assert(
    s.baselines.some((b) => b.startsWith("WH:A:to=X:note=n1")),
    "baseline from original",
  );
}

// --- A→B→C rename chain ---
{
  const store = new KeyMapEditStore();
  const slot = loadA(store);
  store.updateDraft(slot.id, { from_parts: ["B"], output_values: ["X"] }, slot.loaded);
  store.updateDraft(slot.id, { from_parts: ["C"], output_values: ["X"] }, slot.loaded);
  const s = summarize(store);
  assert(s.deletes.join() === "A", "one delete of origin A");
  assert(s.upserts.join() === "C→X", "final insert C");
}

// --- A→B→A revert key ---
{
  const store = new KeyMapEditStore();
  const slot = loadA(store);
  store.updateDraft(slot.id, { from_parts: ["B"], output_values: ["X"] }, slot.loaded);
  store.updateDraft(slot.id, { from_parts: ["A"], output_values: ["X"] }, slot.loaded);
  assert(store.isEmpty() || summarize(store).upserts.length === 0, "back to A pristine");
  // to still X and attrs same → pruned
  assert(store.isEmpty(), "fully pristine after A→B→A");
}

// --- edit then revert to original ---
{
  const store = new KeyMapEditStore();
  const slot = loadA(store);
  store.updateDraft(slot.id, { output_values: ["Y"] }, slot.loaded);
  assert(summarize(store).upserts[0] === "A→Y", "dirty Y");
  store.updateDraft(slot.id, { output_values: ["X"] }, slot.loaded);
  assert(store.isEmpty(), "reverted → no ops");
}

// --- rename via empty key then fill B ---
{
  const store = new KeyMapEditStore();
  const slot = loadA(store);
  store.updateDraft(slot.id, { output_values: ["Y"] }, slot.loaded);
  store.updateDraft(slot.id, { from_parts: [""], output_values: ["Y"] }, slot.loaded);
  store.updateDraft(slot.id, { from_parts: ["B"], output_values: ["Y"] }, slot.loaded);
  const s = summarize(store);
  assert(s.deletes.join() === "A", "delete A");
  assert(s.upserts.join() === "B→Y", "insert B");
}

// --- page change keeps dirty for off-page row ---
{
  const store = new KeyMapEditStore();
  store.setSchema({ arity: 1, editable: [] });
  const page1 = store.adoptPage(
    [{ from_parts: ["A"], output_values: [""] }],
    [],
  );
  store.updateDraft(page1[0]!.id, { output_values: ["Y"] }, page1[0]!.loaded);
  const page2 = store.adoptPage(
    [{ from_parts: ["Z"], output_values: [""] }],
    page1,
  );
  const view = store.viewEntries(page2, []);
  assert(view.length === 1 && view[0]!.from_parts?.[0] === "Z", "page2 shows Z");
  assert(summarize(store).upserts.join() === "A→Y", "A dirty survives page change");
}

// --- save capture keeps mid-save edits ---
{
  const store = new KeyMapEditStore();
  const slot = loadA(store);
  store.updateDraft(slot.id, { output_values: ["Y"] }, slot.loaded);
  const cap = store.captureSave()!;
  assert(cap.delta?.upserts[0]?.output_values?.[0] === "Y", "captured Y");
  store.updateDraft(slot.id, { output_values: ["Z"] }, slot.loaded); // during save
  store.confirmSave(cap.token);
  const s = summarize(store);
  assert(s.upserts.join() === "A→Z", "kept mid-save Z against new original Y");
  const b = store.get(slot.id);
  assert(b?.original?.output_values[0] === "Y", "original rebased to saved Y");
}

// --- revert to pre-save value during Save stays dirty against sent baseline ---
{
  const store = new KeyMapEditStore();
  const slot = loadA(store); // A→X
  store.updateDraft(slot.id, { output_values: ["Y"] }, slot.loaded);
  const cap = store.captureSave()!;
  assert(cap.delta?.upserts[0]?.output_values?.[0] === "Y", "sent Y");
  store.updateDraft(slot.id, { output_values: ["X"] }, slot.loaded); // revert while in flight
  assert(!!store.get(slot.id), "pinned — not pruned against old X baseline");
  store.confirmSave(cap.token);
  const s = summarize(store);
  assert(s.upserts.join() === "A→X", "must send X after WH has Y");
  assert(store.get(slot.id)?.original?.output_values[0] === "Y", "baseline is sent Y");
}

// --- unsent empty draft survives confirm of a sibling insert ---
{
  const store = new KeyMapEditStore();
  store.setSchema({ arity: 1, editable: [] });
  const filled = store.addRow({ from_parts: ["A"], output_values: ["B"] });
  const empty = store.addRow({ from_parts: [""], output_values: [""] });
  const cap = store.captureSave()!;
  assert(cap.sent.has(filled), "filled is sent");
  assert(!cap.sent.has(empty), "empty draft not sent");
  assert(cap.delta?.upserts.length === 1, "only filled in delta");
  store.confirmSave(cap.token);
  assert(!store.get(filled), "filled confirmed away");
  assert(!!store.get(empty), "empty draft still dirty");
  assert(store.toDelta() === null, "empty still not sendable");
}

// --- delete sent INSERT mid-save → pending DELETE of new WH row ---
{
  const store = new KeyMapEditStore();
  store.setSchema({ arity: 1, editable: [] });
  const id = store.addRow({ from_parts: ["N"], output_values: ["Y"] });
  const cap = store.captureSave()!;
  assert(cap.delta?.upserts[0]?.from_parts?.[0] === "N", "insert N sent");
  store.deleteRow(id); // removes from store (was insert)
  store.confirmSave(cap.token);
  const s = summarize(store);
  assert(s.deletes.join() === "N", "pending DELETE N after insert confirmed");
  assert(s.baselines.some((b) => b.startsWith("WH:N:")), "baseline existed for N");
}

// --- conflict path: abortSave keeps draft, releases in-flight ---
{
  const store = new KeyMapEditStore();
  const slot = loadA(store);
  store.updateDraft(slot.id, { output_values: ["Y"] }, slot.loaded);
  const cap = store.captureSave()!;
  assert(store.isSaveInFlight(), "in flight after capture");
  store.abortSave(cap.token);
  assert(!store.isSaveInFlight(), "abort clears capture");
  assert(summarize(store).upserts.join() === "A→Y", "draft kept after abort");
}

// --- abort after revert to baseline: no false dirty ---
{
  const store = new KeyMapEditStore();
  const slot = loadA(store); // A→X
  store.updateDraft(slot.id, { output_values: ["Y"] }, slot.loaded);
  const cap = store.captureSave()!;
  store.updateDraft(slot.id, { output_values: ["X"] }, slot.loaded); // revert while pinned
  assert(!!store.get(slot.id), "pinned during flight");
  assert(store.dirtyCount() === 1, "still present while pinned");
  store.abortSave(cap.token);
  assert(store.toDelta() === null, "nothing sendable");
  assert(store.dirtyCount() === 0, "no false dirty after abort");
  assert(store.isEmpty(), "pruned against pre-save baseline");
}

// --- second capture rejected while first in flight ---
{
  const store = new KeyMapEditStore();
  const slot = loadA(store);
  store.updateDraft(slot.id, { output_values: ["Y"] }, slot.loaded);
  const cap1 = store.captureSave()!;
  store.updateDraft(slot.id, { output_values: ["Z"] }, slot.loaded);
  assert(store.captureSave() === null, "second capture rejected");
  assert(store.isSaveInFlight(), "still first capture");
  // Wrong token must not confirm
  store.confirmSave(cap1.token + 99);
  assert(store.isSaveInFlight(), "wrong token ignored");
  assert(summarize(store).upserts.join() === "A→Z", "Z still draft");
  store.confirmSave(cap1.token);
  assert(!store.isSaveInFlight(), "confirmed");
  assert(summarize(store).upserts.join() === "A→Z", "Z kept vs sent Y");
  assert(store.get(slot.id)?.original?.output_values[0] === "Y", "baseline = sent Y");
}

// --- fuzzy batch 100K: timing ---
{
  const store = new KeyMapEditStore();
  store.setSchema({ arity: 1, editable: [] });
  const page = store.adoptPage(
    Array.from({ length: 200 }, (_, i) => ({
      from_parts: [`p${i}`],
      output_values: [""],
    })),
    [],
  );
  const proposals = Array.from({ length: 100_000 }, (_, i) => ({
    from_parts: [`k${i}`],
    output_values: [`t${i}`],
  }));
  const t0 = performance.now();
  const { newIds } = store.applyProposals(proposals, page);
  const tApply = performance.now() - t0;
  const t1 = performance.now();
  const delta = store.toDelta();
  const tDelta = performance.now() - t1;
  assert(newIds.length === 100_000, "100K inserts");
  assert(delta?.upserts.length === 100_000, "delta 100K upserts");
  console.log(
    `fuzzy 100K: apply=${tApply.toFixed(1)}ms delta=${tDelta.toFixed(1)}ms dirty=${store.dirtyCount()}`,
  );
}

// --- ADR-0037 multi-output ---
{
  const store = new KeyMapEditStore();
  store.setSchema({ arity: 1, editable: [], outputColumns: ["a", "b"] });
  const page = store.adoptPage(
    [{ from_parts: ["K"], output_values: ["1", "2"] }],
    [],
  );
  const slot = page[0]!;
  store.updateDraft(slot.id, { output_values: ["1", "3"] }, slot.loaded);
  const d = store.toDelta()!;
  assert(d.upserts[0]!.output_values?.join() === "1,3", "upsert outputs");
  assert(d.baselines![0]!.outputs?.b === "2", "baseline outputs by name");
  store.updateDraft(slot.id, { output_values: ["1", ""] }, slot.loaded);
  assert(store.toDelta() === null, "empty output not sendable");
  store.updateDraft(slot.id, { output_values: ["1", "2"] }, slot.loaded);
  assert(store.isEmpty(), "revert prunes");
}

// --- Phase 1a P1: range SCD row identity = From + valid_from ---
{
  const store = new KeyMapEditStore();
  store.setSchema({
    arity: 1,
    editable: ["valid_from", "valid_to"],
    validFromColumn: "valid_from",
  });
  const page = store.adoptPage(
    [
      { from_parts: ["A"], output_values: ["X1"], attrs: { valid_from: "2020-01-01", valid_to: "2021-01-01" } },
      { from_parts: ["A"], output_values: ["X2"], attrs: { valid_from: "2021-01-01", valid_to: "" } },
    ],
    [],
  );
  assert(page.length === 2 && page[0]!.id !== page[1]!.id, "versions get distinct RowIds");
  assert(store.rowIdByOriginFrom(["A"], "2021-01-01") === page[1]!.id, "lookup by version");

  // Delete one version → delete carries validFrom; other version untouched.
  store.deleteRow(page[0]!.id, page[0]!.loaded);
  const d = store.toDelta()!;
  assert(d.deleted?.length === 1, "one delete");
  assert(d.deleted![0]!.validFrom === "2020-01-01", "delete carries validFrom");
  assert(d.baselines!.length === 1 && d.baselines![0]!.validFrom === "2020-01-01", "baseline carries validFrom");
  store.clear();

  // Edit valid_from = identity change → delete old version + insert new version.
  const slot = store.adoptPage(
    [{ from_parts: ["A"], output_values: ["X1"], attrs: { valid_from: "2020-01-01", valid_to: "" } }],
    [],
  )[0]!;
  store.updateDraft(slot.id, { attrs: { valid_from: "2020-06-01" } }, slot.loaded);
  const d2 = store.toDelta()!;
  assert(d2.deleted![0]!.validFrom === "2020-01-01", "old version deleted");
  assert(d2.upserts[0]!.attrs?.valid_from === "2020-06-01", "new version upserted");
  assert(
    d2.baselines!.some((b) => !b.existed && b.validFrom === "2020-06-01"),
    "insert baseline carries new validFrom",
  );

  // Missing valid_from → not sendable.
  const id = store.addRow({ from_parts: ["B"], output_values: ["Y"] });
  store.updateDraft(id, { attrs: { valid_from: "" } });
  const d3 = store.toDelta()!;
  assert(!d3.upserts.some((e) => e.from_parts?.[0] === "B"), "SCD insert without valid_from not sent");
}

console.log("keyMapEditStore.test.ts: ok");

// Clean page reload updates the baseline, dirty reload preserves it, successful DELETE clears identity.
{
  const store = new KeyMapEditStore();
  const first = loadA(store);
  const [fresh] = store.adoptPage([{ from_parts: ["A"], output_values: ["remote"], attrs: { note: "n2" } }], [first]);
  assert(fresh.id === first.id && fresh.loaded.output_values[0] === "remote", "clean reload updates origin");
  store.updateDraft(fresh.id, { output_values: ["local"] }, fresh.loaded);
  const [again] = store.adoptPage([{ from_parts: ["A"], output_values: ["changed again"] }], [fresh]);
  assert(again.loaded.output_values[0] === "remote", "dirty origin remains frozen");
  store.deleteRow(again.id, again.loaded);
  const cap = store.captureSave()!;
  assert(cap.sent.has(again.id) && cap.delta?.deleted?.length === 1, "capture uses actual delete delta");
  store.confirmSave(cap.token);
  assert(store.isEmpty() && store.rowIdByOriginFrom(["A"]) === undefined, "confirmed delete removes origin identity");
}
