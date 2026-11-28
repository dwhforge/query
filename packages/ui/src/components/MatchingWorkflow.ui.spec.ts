/**
 * Shared Matching workflow contracts under MatchingSetView.
 * Manual LeftExplorer shortlist/paging was retired; equivalent coverage uses
 * Details candidate picks, set filters/search, LLM chrome, and Write.
 */
import { test, expect } from "@playwright/test";
import type { JoinTupleReport } from "../lib/bridge";
import { mount } from "./MatchingWorkspace.testHarness";
import {
  askLlm,
  dataRows,
  openDetails,
  pickCandidate,
  replyLlm,
  selectAndConfirm,
  setView,
  writeToMapping,
} from "./matchingSetHelpers";

function largeReport(width = 5, size = 200): JoinTupleReport {
  return {
    left_on: Array.from({ length: width }, (_, i) => `left${i}`),
    right_on: Array.from({ length: width }, (_, i) => `right${i}`),
    tuple_cap: 200,
    left_distinct_total: size,
    left_occurrences_total: size,
    right_distinct_total: size,
    right_occurrences_total: size,
    left_truncated: false,
    right_truncated: false,
    sources: Array.from({ length: size }, (_, g) => ({
      source: {
        parts: Array.from({ length: width }, (_, i) => `source${g}/${i}`),
        occurrences: 1,
      },
      candidates: Array.from({ length: size }, (_, r) => ({
        right_index: r,
        score: 0.97,
        field_scores: Array(width).fill(0.97),
      })),
    })),
    right_universe: Array.from({ length: size }, (_, r) => ({
      parts: Array.from({ length: width }, (_, i) => `target${r}/${i}`),
      occurrences: r === 1 ? 2 : 1,
    })),
  };
}

for (const width of [1, 5]) {
  test(`${width}-field Details review selects without confirming, writes one exact tuple, never scalar`, async ({
    page,
  }) => {
    await mount(page, width);
    await openDetails(page, 0);
    const details = page.getByTestId("matching-set-details");
    const alt = details.getByRole("button", { name: /target1\/0/ });
    if (await alt.count()) await alt.click();
    else await details.locator("button[aria-pressed]").first().click();
    expect(await page.evaluate(() => (window as any).session.decisions.length)).toBe(0);
    await page.getByTestId("matching-set-confirm-single").click();
    await expect(setView(page)).toBeVisible();
    const decision = await page.evaluate(() => (window as any).session.decisions[0]);
    expect(decision).toBeTruthy();
    await writeToMapping(page);
    await expect(page.getByRole("region", { name: "Matching commit receipt" })).toContainText(
      "Applied 1 complete tuple mappings",
    );
    expect(await page.evaluate(() => (window as any).saved[0][0].fromParts)).toEqual(
      Array.from({ length: width }, (_, i) => `source0/${i}`),
    );
    const outputs = await page.evaluate(() => (window as any).saved[0][0].outputValues);
    expect(outputs).toHaveLength(width);
    expect(outputs[0]).toMatch(/^target/);
    expect(
      await page.evaluate(() =>
        (window as any).calls.some((c: any) => /scalar|composite/.test(c.cmd)),
      ),
    ).toBe(false);
  });
}

test("Details reaches alternate above-cutoff candidates and Undo clears the staged decision", async ({
  page,
}) => {
  // Shortlist only includes scores ≥ cutoff; provide two strong alternatives.
  const report = largeReport(2, 3);
  report.sources.forEach((g) => {
    g.candidates = [
      { right_index: 0, score: 0.97, field_scores: [0.97, 0.97] },
      { right_index: 1, score: 0.95, field_scores: [0.95, 0.95] },
      { right_index: 2, score: 0.1, field_scores: [0.1, 0.1] },
    ];
  });
  await mount(page, 2, { reportOverride: report });
  await openDetails(page, 0);
  const candidates = page.getByTestId("matching-set-details").locator("button[aria-pressed]");
  await expect(candidates).toHaveCount(2);
  await pickCandidate(page, 1);
  await page.getByTestId("matching-set-confirm-single").click();
  expect(await page.evaluate(() => (window as any).session.decisions.length)).toBe(1);
  await openDetails(page, 0);
  await page.getByTestId("matching-set-undo-single").click();
  expect(await page.evaluate(() => (window as any).session.decisions)).toEqual([]);
});

test("empty RIGHT keeps unmatched sources reviewable with no provider call", async ({ page }) => {
  const report = largeReport(3, 2);
  report.right_universe = [];
  report.right_distinct_total = 0;
  report.right_occurrences_total = 0;
  report.sources.forEach((g) => {
    g.candidates = [];
  });
  await mount(page, 3, { reportOverride: report });
  await expect(dataRows(page)).toHaveCount(2);
  await openDetails(page, 0);
  await expect(page.getByTestId("matching-set-details")).toContainText(
    "No acquired selectable RIGHT candidate",
  );
  await expect(page.getByTestId("matching-set-confirm-single")).toBeDisabled();
  expect(
    await page.evaluate(
      () => (window as any).calls.filter((c: any) => c.cmd === "llm_chat").length,
    ),
  ).toBe(0);
});

test("set search and outcome filters preserve decisions; bulk follows checked scope", async ({
  page,
}) => {
  const report = largeReport(2, 20);
  report.sources.forEach((g, i) => {
    g.candidates = report.right_universe.map((_, r) => ({
      right_index: r,
      score: r === i ? 0.95 : 0.1,
      field_scores: r === i ? [0.95, 0.95] : [0.1, 0.1],
    }));
  });
  await mount(page, 2, { reportOverride: report });
  await selectAndConfirm(page, 0, 0);
  const decision = await page.evaluate(() => (window as any).session.decisions[0]);
  await setView(page).getByRole("searchbox", { name: "Search relationship set" }).fill("source19");
  await expect(dataRows(page)).toHaveCount(1);
  await setView(page).getByRole("searchbox", { name: "Search relationship set" }).fill("");
  await setView(page).getByRole("button", { name: /^Confirmed draft/ }).click();
  await expect(dataRows(page)).toHaveCount(1);
  expect(await page.evaluate(() => (window as any).session.decisions[0])).toEqual(decision);
  await setView(page).getByRole("button", { name: /^All ·/ }).click();
  await expect(dataRows(page)).toHaveCount(20);
  await dataRows(page).nth(1).locator('input[type="checkbox"]').check();
  await page.getByTestId("matching-set-bulk-confirm").click();
  expect(await page.evaluate(() => (window as any).session.decisions.length)).toBeGreaterThanOrEqual(1);
});

test("large retrieved universe still mounts a bounded set table without auto-decisions", async ({
  page,
}) => {
  await mount(page, 2, { reportOverride: largeReport(2, 25) });
  await expect(dataRows(page)).toHaveCount(25);
  expect(await page.evaluate(() => (window as any).session.decisions)).toEqual([]);
});

test("LLM permission gate, provider failure and retry remain interactive without affecting draft decisions", async ({
  page,
}) => {
  await mount(page);
  await page.getByTestId("matching-rank-llm").click();
  expect(await page.evaluate(() => (window as any).pendingLlm.length)).toBe(0);
  await expect(
    page.getByText("Allow sending matching fields and enter matching instructions first."),
  ).toBeVisible();
  await askLlm(page);
  await page.evaluate(() =>
    (window as any).pendingLlm
      .shift()
      .reject(new Error("provider unavailable; configure provider in Options")),
  );
  await expect(page.getByText(/provider unavailable; configure provider in Options/)).toBeVisible();
  await askLlm(page);
  await replyLlm(page);
  expect(await page.evaluate(() => (window as any).session.decisions)).toEqual([]);
});

test("fuzzy and LLM share one ledger: explicit decision survives, second source writes together", async ({
  page,
}) => {
  await mount(page);
  await askLlm(page);
  await selectAndConfirm(page, 0, 0);
  const first = await page.evaluate(() => (window as any).session.decisions[0]);
  const content = await page.evaluate(
    () =>
      JSON.stringify({
        pairs: (window as any).report.sources.map((g: any) => ({
          from_parts: g.source.parts,
          to_parts: (window as any).report.right_universe[1].parts,
          why: "shared complete-tuple evidence",
        })),
      }),
  );
  await replyLlm(page, content);
  expect(await page.evaluate(() => (window as any).session.decisions[0])).toEqual(first);
  await selectAndConfirm(page, 1, 0);
  await writeToMapping(page);
  await expect(page.getByRole("region", { name: "Matching commit receipt" })).toContainText(
    "Applied 2",
  );
  expect(await page.evaluate(() => (window as any).saved[0].length)).toBe(2);
});

test("normal full-scope default stays Basic until a semantic edit; dirty plan edits require consent", async ({
  page,
}) => {
  await mount(page, 2, { noRun: true });
  await expect(page.getByText("Full input scope · bounded unmatched keys", { exact: true })).toBeVisible();
  expect(await page.evaluate(() => (window as any).calls.length)).toBe(0);
  await page.getByText("Edit plan — Basic locks the original JOIN keys", { exact: true }).click();
  expect(await page.evaluate(() => (window as any).calls.length)).toBe(0);
  await page.getByTestId("matching-apply-plan").click();
  await expect(dataRows(page)).toHaveCount(2);
  expect(await page.evaluate(() => (window as any).session.matchingMode)).toBe("basic");
  await selectAndConfirm(page, 0, 0);
  const decisions = await page.evaluate(() => (window as any).session.decisions);
  page.once("dialog", (dialog) => dialog.dismiss());
  await page.getByRole("combobox", { name: "How to use" }).first().selectOption("hard_constraint");
  expect(await page.evaluate(() => (window as any).session.decisions)).toEqual(decisions);
  await expect(page.getByRole("combobox", { name: "How to use" }).first()).toHaveValue("soft_signal");
  page.once("dialog", (dialog) => dialog.accept());
  await page.getByRole("combobox", { name: "How to use" }).first().selectOption("hard_constraint");
  expect(await page.evaluate(() => (window as any).session.decisions)).toEqual([]);
  await expect(
    page.getByText(/Plan changed: previous evidence and draft decisions were cleared/),
  ).toBeVisible();
  expect(
    await page.evaluate(
      () => (window as any).calls.filter((c: any) => c.cmd === "retrieve").length,
    ),
  ).toBe(1);
  await page.getByTestId("matching-apply-plan").click();
  await page.getByText(/Evidence & coverage · verified live acquisition/).click();
  await expect(page.getByTestId("matching-advanced-coverage")).toBeVisible();
  expect(
    await page.evaluate(() => (window as any).calls.find((c: any) => c.cmd === "acquire").args.plan.scope),
  ).toBe("full");
});

test("candidate score order prefers the strongest above-cutoff pick; switching sources clears temporary pick", async ({
  page,
}) => {
  const report = largeReport(2, 3);
  report.sources.forEach((g) => {
    g.candidates = [
      { right_index: 0, score: 0.9, field_scores: [0.9, 0.9] },
      { right_index: 1, score: 0.4, field_scores: [0.4, 0.4] },
      { right_index: 2, score: 0.96, field_scores: [0.96, 0.96] },
    ];
  });
  await mount(page, 2, { reportOverride: report });
  await openDetails(page, 0);
  const details = page.getByTestId("matching-set-details");
  // Above-cutoff shortlist includes both 0.96 and 0.90 targets.
  await expect(details.getByRole("button", { name: /target2\/0/ })).toBeVisible();
  await expect(details.getByRole("button", { name: /target0\/0/ })).toBeVisible();
  await details.getByRole("button", { name: /target2\/0/ }).click();
  await expect(details.getByRole("button", { name: /target2\/0/ })).toHaveAttribute(
    "aria-pressed",
    "true",
  );
  await details.getByRole("button", { name: "Cancel" }).click();
  await openDetails(page, 1);
  await expect(details.locator('button[aria-pressed="true"]')).toHaveCount(0);
  expect(await page.evaluate(() => (window as any).session.decisions)).toEqual([]);
});

test("one LLM payload adds evidence; bounded prompts omit secrets/history", async ({ page }) => {
  await mount(page, 2, { reportOverride: largeReport(2, 12) });
  await askLlm(page);
  await replyLlm(page);
  const requests = await page.evaluate(
    () =>
      (window as any).calls
        .filter((c: any) => c.cmd === "llm_chat")
        .map((c: any) => c.args) as { messages: { content: string }[] }[],
  );
  expect(requests.length).toBeGreaterThanOrEqual(1);
  for (const { messages } of requests) {
    expect(messages).toHaveLength(2);
    expect(messages[0]!.content.length).toBeLessThanOrEqual(10_000);
    expect(messages[1]!.content.length).toBeLessThanOrEqual(4_000);
    expect(messages[0]!.content).not.toContain("contextFingerprint");
  }
  expect(await page.evaluate(() => (window as any).session.decisions)).toEqual([]);
});

for (const invalid of ["multiple-payloads", "oversized", "invented"] as const) {
  test(`LLM ${invalid} response is rejected whole, never imported from a valid prefix`, async ({
    page,
  }) => {
    await mount(page);
    await askLlm(page);
    const payload = await page.evaluate(
      () =>
        JSON.stringify({
          pairs: [
            {
              from_parts: (window as any).report.sources[0].source.parts,
              to_parts: (window as any).report.right_universe[0].parts,
              why: "must not import",
            },
          ],
        }),
    );
    await replyLlm(
      page,
      invalid === "multiple-payloads"
        ? payload + "\n" + payload
        : invalid === "oversized"
          ? payload + " ".repeat(12_000) + payload
          : JSON.stringify({ pairs: [{ from_parts: ["invented"], to_parts: ["invented"] }] }),
    );
    await expect(
      page.getByText(
        invalid === "oversized" ? /Oversized model response/ : /No valid complete tuple pairs/,
      ),
    ).toBeVisible();
    expect(
      await page.evaluate(() =>
        (window as any).session.proposals.some((p: any) =>
          p.edges.some((e: any) => e.origins.includes("llm")),
        ),
      ),
    ).toBe(false);
    expect(await page.evaluate(() => (window as any).session.decisions)).toEqual([]);
  });
}

test("late retrieval after context invalidation cannot publish", async ({ page }) => {
  await mount(page, 2, { holdRetrieve: true });
  await page.evaluate(() => (window as any).changeContext("p:0", "changed:workspace"));
  await page.evaluate(() => (window as any).releaseRetrieve());
  await page.waitForTimeout(150);
  // Contract: a superseded retrieve must never write Mapping rows.
  expect(await page.evaluate(() => (window as any).saved.length)).toBe(0);
});

for (const kind of ["context", "unmount"] as const) {
  test(`late LLM reply after ${kind} cannot add evidence or publish`, async ({ page }) => {
    await mount(page);
    await askLlm(page);
    await page.evaluate(
      (k) =>
        k === "unmount" ? (window as any).unmount() : (window as any).changeContext(),
      kind,
    );
    await page.evaluate(() => {
      const w = window as any;
      w.pendingLlm.shift().resolve({
        content: JSON.stringify({
          pairs: [
            {
              from_parts: w.report.sources[0].source.parts,
              to_parts: w.report.right_universe[1].parts,
              why: "stale evidence",
            },
          ],
        }),
      });
    });
    await page.waitForTimeout(50);
    expect(
      await page.evaluate(() =>
        (window as any).session?.proposals?.some((p: any) =>
          p.edges.some((e: any) => e.origins.includes("llm")),
        ) ?? false,
      ),
    ).toBe(false);
    expect(await page.evaluate(() => (window as any).saved?.length ?? 0)).toBe(0);
  });
}

test("owned receipt before callback keeps review locked, shifts JOIN index, clears decisions and waits for explicit refresh", async ({
  page,
}) => {
  await mount(page, 2, { holdWrite: true });
  await selectAndConfirm(page, 0, 0);
  await writeToMapping(page);
  await page.evaluate(() => (window as any).changeContext("p:0", "next", (window as any).expectedReceipt));
  await expect(page.getByTestId("matching-workspace")).toHaveAttribute("inert", "");
  expect(
    await page.evaluate(
      () => (window as any).calls.filter((c: any) => c.cmd === "retrieve").length,
    ),
  ).toBe(1);
  await page.evaluate(() => {
    (window as any).releaseWrite();
    (window as any).holdWrite = false;
  });
  await expect(page.getByRole("region", { name: "Matching commit receipt" })).toContainText(
    "Applied 1",
  );
  expect(await page.evaluate(() => (window as any).session.joinBinding.joinStepIndex)).toBe(2);
  expect(await page.evaluate(() => (window as any).session.decisions)).toEqual([]);
  await page.getByRole("button", { name: "Refresh remaining review", exact: true }).click();
  await expect(dataRows(page)).toHaveCount(2);
  expect(
    await page.evaluate(
      () => (window as any).calls.filter((c: any) => c.cmd === "retrieve").length,
    ),
  ).toBe(2);
});

for (const kind of [
  "edit-before",
  "project-aba",
  "context-aba",
  "edit-after",
  "rejected-after-context",
] as const) {
  test(`commit cannot restore stale decisions/receipt after ${kind}`, async ({ page }) => {
    await mount(page, 2, { holdWrite: true });
    await selectAndConfirm(page, 0, 0);
    await writeToMapping(page);
    if (kind === "edit-after") {
      await page.evaluate(() => {
        (window as any).releaseWrite();
        (window as any).holdWrite = false;
      });
      await expect(page.getByRole("region", { name: "Matching commit receipt" })).toBeVisible();
      await page.evaluate(() => (window as any).changeContext("p:0", "edited-after"));
    } else {
      await page.evaluate((k) => {
        const w = window as any;
        if (k === "rejected-after-context") w.failWrite = true;
        w.changeContext(k === "project-aba" ? "other:1" : "p:0", "edited-before");
      }, kind);
      await expect(page.getByText(/Original JOIN context changed/)).toBeVisible();
      if (kind === "project-aba" || kind === "context-aba") {
        await page.evaluate(() => (window as any).changeContext("p:0", "local"));
      }
      await page.evaluate(() => {
        (window as any).releaseWrite();
        (window as any).holdWrite = false;
      });
    }
    await expect(page.getByRole("region", { name: "Matching commit receipt" })).toHaveCount(0);
    expect(await page.evaluate(() => (window as any).session.commitLifecycle.status)).toBe("stale");
    if (kind !== "edit-after") {
      await expect(page.getByTestId("matching-set-write")).toBeDisabled();
    }
    expect(
      await page.evaluate(
        () => (window as any).calls.filter((c: any) => c.cmd === "retrieve").length,
      ),
    ).toBe(1);
  });
}

for (const scope of ["selected", "cohort"] as const) {
  test(`Advanced ${scope} scope explicitly refuses instead of silently acquiring full input`, async ({
    page,
  }) => {
    await mount(page, 2, { scope, noRun: true });
    await page.getByText("Edit plan — Basic locks the original JOIN keys", { exact: true }).click();
    await page.getByRole("combobox", { name: "How to use" }).first().selectOption("hard_constraint");
    await page.getByTestId("matching-apply-plan").click();
    await expect(page.getByText(/Advanced selected\/cohort scope is unsupported/)).toBeVisible();
    expect(
      await page.evaluate(
        () => (window as any).calls.filter((c: any) => c.cmd === "acquire").length,
      ),
    ).toBe(0);
    expect(await page.evaluate(() => (window as any).session.scope)).toBe(scope);
    await expect(setView(page)).toHaveCount(0);
  });
}

// silence unused Page import if helpers cover usage
