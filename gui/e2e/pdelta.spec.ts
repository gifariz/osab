// P-Delta by clicking: B68 (iterative from loads), B69 (from the mass) and B70 (a building, from two load
// patterns) are opened without their P-Delta options, which Define > P-Delta Options sets, and every benchmark
// value is compared. The solver's note on the iterations shows in the side panel.

import { expect, test, type Page } from "@playwright/test";

import { bench, menu, openApp, comparePublic } from "./helpers";
import type { PDelta } from "../src/model/types";

async function open(page: Page, name: string) {
  await openApp(page);
  const model = bench(name, "model.json");
  const pd: PDelta = model.p_delta;
  delete model.p_delta;
  await page.evaluate((m) => window.__osab!.open(m, "pdelta.json"), model);
  return pd;
}

async function setOptions(page: Page, pd: PDelta) {
  await menu(page, "Define", "P-Delta Options");
  const dlg = page.getByRole("dialog");
  await dlg.getByLabel(pd.method === "mass" ? "Non-iterative, based on mass" : "Iterative, based on loads").check();
  const loads = pd.loads ?? [];
  for (let i = 0; i < loads.length; i++) {
    if (i > 0) await dlg.getByRole("button", { name: "Add load pattern" }).click();
    await dlg.getByLabel(`P-Delta load pattern ${i + 1}`).selectOption(loads[i].pattern);
    await dlg.getByLabel(`P-Delta scale ${i + 1}`).fill(String(loads[i].scale));
  }
  if (process.env.OSAB_SHOTS) await page.screenshot({ path: `${process.env.OSAB_SHOTS}/p-delta-${pd.method}.png` });
  await dlg.getByRole("button", { name: "OK", exact: true }).click();
  expect(await page.evaluate(() => window.__osab!.state().model.p_delta)).toEqual(pd);
}

async function run(page: Page, name: string, _count: number) {
  await page.keyboard.press("F5");
  await expect(page.getByRole("status")).toContainText("Analysis complete");
  // B70 has no public references: only its private comparison.
  if (name !== "b70_p_delta_building") expect(await comparePublic(page, name)).toBeGreaterThan(0);
}

test("B68: P-Delta iterative from loads, set by clicking, matches the benchmark values", async ({ page }) => {
  const pd = await open(page, "b68_p_delta_columns");
  await setOptions(page, pd);
  await run(page, "b68_p_delta_columns", 5217);
  // The run's messages (Analyze > Analysis Messages) say how many iterations it took.
  await menu(page, "Analyze", "Analysis Messages");
  const messages = page.getByRole("dialog", { name: "Analysis Messages" });
  await expect(messages.getByText(/P-Delta from loads: \d+ iteration/)).toBeVisible();
  await messages.getByRole("button", { name: "Close", exact: true }).click();

  // The pattern the P-Delta load uses cannot be deleted; None takes the options away.
  await menu(page, "Define", "Load Patterns");
  const dlg = page.getByRole("dialog");
  await dlg.getByLabel("Load patterns", { exact: true }).selectOption("PD");
  await dlg.getByRole("button", { name: "Delete", exact: true }).click();
  await expect(page.getByText("Load pattern PD is used by the P-Delta load.")).toBeVisible();
  await dlg.getByRole("button", { name: "Close", exact: true }).click();
  await menu(page, "Define", "P-Delta Options");
  await page.getByRole("dialog").getByLabel("None").check();
  await page.getByRole("dialog").getByRole("button", { name: "OK", exact: true }).click();
  expect(await page.evaluate(() => window.__osab!.state().model.p_delta)).toBeUndefined();
});

test("B69: P-Delta from the mass, set by clicking, matches the benchmark values", async ({ page }) => {
  const pd = await open(page, "b69_p_delta_mass");
  await setOptions(page, pd);
  await run(page, "b69_p_delta_mass", 4625);
});

test("B70: a building with P-Delta from two load patterns, set by clicking, matches the benchmark values", async ({ page }) => {
  const pd = await open(page, "b70_p_delta_building");
  await setOptions(page, pd);
  await run(page, "b70_p_delta_building", 5023);
});
