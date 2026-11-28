/** Shared MatchingSetView helpers for component Playwright suites. */
import { expect, type Page } from "@playwright/test";

export const setView = (page: Page) => page.getByTestId("matching-set-view");
export const table = (page: Page) =>
  setView(page).getByRole("region", { name: "Proposed relationships table" });
/** Data rows only (excludes sticky header). */
export const dataRows = (page: Page) => table(page).locator("tbody tr");

export async function openDetails(page: Page, rowIndex = 0) {
  // Close a leftover details drawer before opening another row.
  const open = page.getByTestId("matching-set-details");
  if (await open.count()) {
    await open.getByRole("button", { name: "Close" }).click().catch(() => {});
    await expect(open).toHaveCount(0);
  }
  await dataRows(page).nth(rowIndex).getByRole("button", { name: "Details" }).click({ timeout: 10_000 });
  await expect(page.getByTestId("matching-set-details")).toBeVisible({ timeout: 10_000 });
}

export async function pickCandidate(page: Page, candidateIndex = 0) {
  const details = page.getByTestId("matching-set-details");
  const candidates = details.locator("button[aria-pressed]");
  await expect(candidates.first()).toBeVisible();
  await candidates.nth(candidateIndex).click();
  await expect(candidates.nth(candidateIndex)).toHaveAttribute("aria-pressed", "true");
}

/** Select a RIGHT candidate without confirming — decision count must not increase. */
export async function selectWithoutConfirm(page: Page, rowIndex = 0, candidateIndex = 0) {
  const before = await page.evaluate(() => (window as any).session.decisions.length);
  await openDetails(page, rowIndex);
  await pickCandidate(page, candidateIndex);
  expect(await page.evaluate(() => (window as any).session.decisions.length)).toBe(before);
}

export async function confirmSelected(page: Page) {
  await page.getByTestId("matching-set-confirm-single").click();
  await expect(page.getByTestId("matching-set-details")).toHaveCount(0);
}

export async function selectAndConfirm(
  page: Page,
  rowIndex = 0,
  candidateIndex = 0,
) {
  await selectWithoutConfirm(page, rowIndex, candidateIndex);
  await confirmSelected(page);
}

export async function writeToMapping(page: Page) {
  await page.getByTestId("matching-set-write").click();
}

export async function askLlm(page: Page) {
  await page
    .getByRole("checkbox", { name: "Allow sending matching fields to external LLM" })
    .check();
  await page.getByTestId("matching-rank-llm").click();
  await expect.poll(() => page.evaluate(() => (window as any).pendingLlm.length)).toBe(1);
}

export async function replyLlm(page: Page, content?: string) {
  await page.evaluate((c) => {
    const w = window as any;
    w.pendingLlm.shift().resolve({
      content:
        c ??
        JSON.stringify({
          pairs: w.report.sources.map((g: any) => ({
            from_parts: g.source.parts,
            to_parts: w.report.right_universe[0].parts,
            why: "reviewed evidence",
          })),
        }),
    });
  }, content);
  await expect(page.getByTestId("matching-rank-llm")).toBeEnabled();
}
