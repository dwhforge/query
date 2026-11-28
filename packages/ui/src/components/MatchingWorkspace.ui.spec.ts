/**
 * Matching workspace contracts against MatchingSetView (ADR-0051/0052 set-first UI).
 * Explorer-only layout assertions were retired with LeftExplorer composition.
 */
import { test, expect } from "@playwright/test";
import { mount } from "./MatchingWorkspace.testHarness";
import {
  askLlm,
  confirmSelected,
  dataRows,
  openDetails,
  pickCandidate,
  replyLlm,
  selectAndConfirm,
  selectWithoutConfirm,
  setView,
  writeToMapping,
} from "./matchingSetHelpers";

test("one click selects a RIGHT candidate without deciding, then Confirm stages it", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await mount(page, 2);
  await selectWithoutConfirm(page, 0, 0);
  await expect(page.getByTestId("matching-set-confirm-single")).toBeEnabled();
  await confirmSelected(page);
  expect(await page.evaluate(() => (window as any).session.decisions.length)).toBe(1);
});

test("Details pick and Confirm are separate; Undo clears the staged decision", async ({ page }) => {
  await mount(page, 2);
  await selectWithoutConfirm(page, 0, 0);
  expect(await page.evaluate(() => (window as any).session.decisions)).toEqual([]);
  await confirmSelected(page);
  expect(await page.evaluate(() => (window as any).session.decisions.length)).toBe(1);
  await openDetails(page, 0);
  await page.getByTestId("matching-set-undo-single").click();
  expect(await page.evaluate(() => (window as any).session.decisions)).toEqual([]);
});

test("relationship set is the primary review surface above Write to Mapping", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await mount(page, 2);
  const set = setView(page);
  await expect(set).toBeVisible();
  await expect(dataRows(page)).toHaveCount(2);
  const [tableBox, writeBox] = await Promise.all([
    set.getByRole("region", { name: "Proposed relationships table" }).boundingBox(),
    page.getByTestId("matching-set-write").boundingBox(),
  ]);
  expect(tableBox && writeBox).toBeTruthy();
  expect(writeBox!.y).toBeGreaterThan(tableBox!.y);
  await expect(page.getByTestId("matching-set-write")).toBeDisabled();
});

test("Browsing candidates in Details never confirms or writes", async ({ page }) => {
  await mount(page, 2);
  await openDetails(page, 0);
  await pickCandidate(page, 0);
  expect(await page.evaluate(() => (window as any).session.decisions)).toEqual([]);
  expect(await page.evaluate(() => (window as any).saved.length)).toBe(0);
  await page.getByTestId("matching-set-details").getByRole("button", { name: "Cancel" }).click();
  expect(await page.evaluate(() => (window as any).session.decisions)).toEqual([]);
});

test("2-key shared review: no preaccept, explicit confirms, undo, write receipt", async ({ page }) => {
  const width = 2;
  await mount(page, width);
  expect(await page.evaluate(() => (window as any).session.decisions)).toEqual([]);
  const s = await page.evaluate(() => (window as any).session);
  expect(s.plan.outputs).toEqual(s.joinBinding.rightOn);
  await page.getByText("Edit plan — Basic locks the original JOIN keys", { exact: true }).click();
  await expect(page.getByRole("combobox").first()).toBeDisabled();
  await page.getByText("Edit plan — Basic locks the original JOIN keys", { exact: true }).click();

  await selectAndConfirm(page, 0, 0);
  await selectAndConfirm(page, 1, 0);
  expect(await page.evaluate(() => (window as any).session.decisions.length)).toBe(2);

  await openDetails(page, 0);
  await page.getByTestId("matching-set-undo-single").click();
  expect(await page.evaluate(() => (window as any).session.decisions.length)).toBe(1);
  await selectAndConfirm(page, 0, 0);

  await writeToMapping(page);
  await expect(page.getByRole("region", { name: "Matching commit receipt" })).toContainText(
    "Applied 2 complete tuple mappings",
  );
  expect(await page.evaluate(() => (window as any).saved[0][0].outputValues.length)).toBe(width);
  expect(await page.evaluate(() => (window as any).calls.filter((c: any) => c.cmd === "retrieve").length)).toBe(1);
  await page.getByRole("button", { name: "Refresh remaining review" }).click();
  await expect(setView(page)).toBeVisible();
  expect(await page.evaluate(() => (window as any).calls.filter((c: any) => c.cmd === "retrieve").length)).toBe(2);
  expect(await page.evaluate(() => (window as any).session.decisions)).toEqual([]);
});

test("high-confidence bulk confirm stages eligible checked rows without writing", async ({ page }) => {
  // Every RIGHT must be scored for bulk eligibility (universe completeness).
  const width = 2;
  const report = {
    left_on: ["left0", "left1"],
    right_on: ["right0", "right1"],
    tuple_cap: 200,
    left_distinct_total: 2,
    left_occurrences_total: 5,
    right_distinct_total: 2,
    right_occurrences_total: 3,
    left_truncated: false,
    right_truncated: false,
    sources: [0, 1].map((g) => ({
      source: { parts: [`source${g}/0`, `source${g}/1`], occurrences: g + 2 },
      candidates: [0, 1].map((r) => ({
        right_index: r,
        score: r === g ? 0.96 : 0.1,
        field_scores: [r === g ? 0.96 : 0.1, r === g ? 0.96 : 0.1],
      })),
    })),
    right_universe: [0, 1].map((g) => ({
      parts: [`target${g}/0`, `target${g}/1`],
      occurrences: g + 1,
    })),
  };
  await mount(page, width, { reportOverride: report });
  await page.locator('input[aria-label="Select all visible LEFT keys"]').check();
  const bulk = page.getByTestId("matching-set-bulk-confirm");
  await expect(bulk).toBeEnabled();
  await bulk.click();
  expect(await page.evaluate(() => (window as any).session.decisions.length)).toBe(2);
  expect(await page.evaluate(() => (window as any).saved.length)).toBe(0);
});

test("NULL / incomplete sources stay visible and unsafe confirmation stays disabled", async ({ page }) => {
  await mount(page, 2, { nullSource: true, incomplete: true });
  await openDetails(page, 0);
  await expect(page.getByTestId("matching-set-details")).toContainText("NULL");
  await expect(page.getByTestId("matching-set-confirm-single")).toBeDisabled();
});

test("failed write retains decisions and permits retry; pending locks the workspace", async ({ page }) => {
  await mount(page, 3, { failWrite: true, holdWrite: true });
  await selectAndConfirm(page, 0, 0);
  await writeToMapping(page);
  await expect(page.getByTestId("matching-workspace")).toHaveAttribute("inert", "");
  await page.evaluate(() => {
    (window as any).releaseWrite();
    (window as any).holdWrite = false;
  });
  await expect(page.getByText(/Apply refused; no publication/)).toBeVisible();
  expect(await page.evaluate(() => (window as any).session.decisions.length)).toBe(1);
  await page.evaluate(() => {
    (window as any).failWrite = false;
  });
  await writeToMapping(page);
  await expect(page.getByRole("region", { name: "Matching commit receipt" })).toContainText(
    "Applied 1 complete tuple mappings",
  );
});

test("late LLM alternatives preserve the latest explicit decision", async ({ page }) => {
  await mount(page, 2);
  await askLlm(page);
  await selectAndConfirm(page, 0, 0);
  const decision = await page.evaluate(() => (window as any).session.decisions[0]);
  await page.evaluate(() => {
    const w = window as any;
    w.pendingLlm.shift().resolve({
      content: JSON.stringify({
        pairs: [
          {
            from_parts: w.report.sources[0].source.parts,
            to_parts: w.report.right_universe[1].parts,
            why: "late competing alternative",
          },
        ],
      }),
    });
  });
  await expect.poll(() =>
    page.evaluate(() =>
      (window as any).session.proposals.some((p: any) =>
        p.edges?.some((e: any) => e.origins?.includes("llm")),
      ),
    ),
  ).toBe(true);
  expect(await page.evaluate(() => (window as any).session.decisions[0])).toEqual(decision);
});

test("Advanced live run: semantic edit confirms, disclosure never re-runs, verified commit + refresh", async ({ page }) => {
  await mount(page, 2);
  await selectAndConfirm(page, 0, 0);
  expect(await page.evaluate(() => (window as any).session.decisions.length)).toBe(1);

  await page.getByText("Edit plan — Basic locks the original JOIN keys", { exact: true }).click();
  page.once("dialog", (dialog) => dialog.accept());
  await page.locator('section[aria-label="Matching plan"] select').nth(0).selectOption("hard_constraint");
  expect(await page.evaluate(() => (window as any).session.decisions.length)).toBe(0);

  await page.getByRole("button", { name: "1. Find matches", exact: true }).click();
  await page.getByText(/Evidence & coverage · verified live acquisition/).click();
  await expect(page.getByTestId("matching-advanced-coverage")).toBeVisible();
  // Advanced keeps explorer chrome until residual lookup migrates into SetView.
  await expect(setView(page)).toHaveCount(0);
  await expect(page.getByRole("region", { name: "Source explorer" }).or(page.getByLabel("LEFT records"))).toBeVisible();
  expect(await page.evaluate(() => (window as any).calls.filter((c: any) => c.cmd === "acquire").length)).toBe(1);
  let s = await page.evaluate(() => (window as any).session);
  expect(s.matchingMode).toBe("advanced");
  const runId = s.advancedRun.id;

  await page.getByText("Edit plan — confirmed Advanced live plan", { exact: true }).click();
  await page.getByText("Edit plan — confirmed Advanced live plan", { exact: true }).click();
  expect(await page.evaluate(() => (window as any).calls.filter((c: any) => c.cmd === "acquire").length)).toBe(1);
  expect(await page.evaluate(() => (window as any).session.advancedRun?.id)).toBe(runId);

  await page.locator('section[aria-label="Matching plan"] select').nth(0).selectOption("reference_context");
  s = await page.evaluate(() => (window as any).session);
  expect(s.advancedRun).toBe(undefined);
  expect(s.proposals.length).toBe(0);

  await page.getByRole("button", { name: "1. Find matches", exact: true }).click();
  await page.getByText(/Evidence & coverage · verified live acquisition/).click();
  await expect(page.getByTestId("matching-advanced-coverage")).toBeVisible();
  expect(await page.evaluate(() => (window as any).calls.filter((c: any) => c.cmd === "acquire").length)).toBe(2);

  await page.getByRole("button", { name: "Select suggested candidate", exact: true }).click();
  await page.getByRole("button", { name: "Confirm selected candidate", exact: true }).click();
  await expect.poll(() => page.evaluate(() => (window as any).session.decisions.length)).toBe(1);
  await page.getByTestId("matching-save").click();
  await expect(page.getByRole("region", { name: "Matching commit receipt" })).toContainText(
    "Applied 1 complete tuple mappings",
  );
  expect(await page.evaluate(() => (window as any).calls.filter((c: any) => c.cmd === "verify").length)).toBe(1);
  const materialized = await page.evaluate(() => (window as any).saved[0][0]);
  expect(materialized.sourceParts).toEqual(["Acme", "US"]);
  expect(materialized.outputValues).toEqual(["Acme Inc", "United States"]);

  await page.getByRole("button", { name: "Refresh remaining review", exact: true }).click();
  await page.getByText(/Evidence & coverage · verified live acquisition/).click();
  await expect(page.getByTestId("matching-advanced-coverage")).toBeVisible();
  expect(await page.evaluate(() => (window as any).calls.filter((c: any) => c.cmd === "acquire").length)).toBe(3);
});
