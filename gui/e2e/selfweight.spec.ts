// Self-weight by clicking: B47 is opened without its material weight and self-weight multipliers, they are
// entered in Define > Materials and Define > Load Patterns, and every reference value is compared. A new model
// gets the usual defaults (Dead with multiplier 1, concrete and steel unit weights).

import { expect, test } from "@playwright/test";

import { bench, fill, menu, openApp, newModelSteps, comparePublic } from "./helpers";

test("self-weight B47 entered by clicking matches the reference values", async ({ page }) => {
  await openApp(page);
  const model = bench("b47_self_weight", "model.json");
  const plain = structuredClone(model);
  for (const m of plain.materials) delete m.weight;
  for (const c of plain.load_cases) delete c.self_weight;
  await page.evaluate((m) => window.__osab!.open(m, "b47.json"), plain);

  await menu(page, "Define", "Materials");
  await fill(page, "Weight per unit volume", "24");
  await page.getByRole("dialog").getByRole("button", { name: "Apply", exact: true }).click();
  await page.getByRole("dialog").getByRole("button", { name: "Close", exact: true }).click();

  await menu(page, "Define", "Load Patterns");
  const dlg = page.getByRole("dialog");
  for (const [id, sw] of [
    ["DEAD", "1"],
    ["HALF", "0.5"],
  ]) {
    await dlg.getByLabel("Load patterns", { exact: true }).selectOption(id);
    await fill(page, "Self weight multiplier", sw);
    if (process.env.OSAB_SHOTS) await page.screenshot({ path: `${process.env.OSAB_SHOTS}/selfweight-${id}.png` });
    await dlg.getByRole("button", { name: "Apply", exact: true }).click();
  }
  await dlg.getByRole("button", { name: "Close", exact: true }).click();

  const m = await page.evaluate(() => window.__osab!.state().model);
  // The app gives the material its type (concrete, from E).
  expect(m.materials).toEqual(model.materials.map((x: object) => ({ ...x, type: "concrete" })));
  expect(m.load_patterns.map((c) => c.self_weight)).toEqual([1, 0.5]);

  await page.keyboard.press("F5");
  await expect(page.getByText("Analysis complete. Equilibrium check passed.")).toBeVisible();
  expect(await comparePublic(page, "b47_self_weight")).toBeGreaterThan(0);
});

test("a new model has the usual self-weight defaults", async ({ page }) => {
  await openApp(page);
  await menu(page, "File", "New Model");
  await newModelSteps(page);
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  const m = await page.evaluate(() => window.__osab!.state().model);
  expect(m.load_patterns[0]).toMatchObject({ id: "Dead", type: "dead", self_weight: 1 });
  expect(m.load_patterns[1]).toMatchObject({ id: "Live", type: "live" });
  expect(m.materials.map((x) => x.weight)).toEqual([76.9729, 23.5631]);
});
