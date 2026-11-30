// File > New Model (ROADMAP 19s): Model Initialization (built-in settings, saved as the user's defaults), the
// quick templates with uniform grid and simple story data, and a template's own window.

import { expect, test } from "@playwright/test";

import { menu, openApp } from "./helpers";

test("a steel deck from the quick templates, then a flat slab with the saved defaults that analyses", async ({ page }) => {
  await openApp(page);
  await menu(page, "File", "New Model");
  const dlg = page.getByRole("dialog");
  await expect(dlg).toHaveAccessibleName("Model Initialization");
  await dlg.getByRole("radio", { name: "Use built-in settings with:" }).check();
  await dlg.getByLabel("Region for default materials").selectOption("metric");
  await dlg.getByLabel("Save these as my default settings").check();
  await dlg.getByRole("button", { name: "OK" }).click();

  // 3 x 3 grid lines 8 m apart; two stories, 4 m at the bottom and 3 m above.
  await expect(dlg).toHaveAccessibleName("New Model Quick Templates");
  await dlg.getByLabel("Number of grid lines in X").fill("3");
  await dlg.getByLabel("Number of grid lines in Y").fill("3");
  await dlg.getByLabel("Spacing in X").fill("8");
  await dlg.getByLabel("Spacing in Y").fill("8");
  await dlg.getByLabel("Number of stories").fill("2");
  await dlg.getByLabel("Typical story height").fill("3");
  await dlg.getByLabel("Bottom story height").fill("4");
  await dlg.getByRole("radio", { name: "Steel Deck" }).click();
  await dlg.getByRole("button", { name: "OK" }).click();

  await expect(dlg).toHaveAccessibleName("Steel Deck: Structural Geometry and Properties");
  await dlg.getByRole("radio", { name: "Perimeter" }).check();
  await dlg.getByLabel("Dead load (additional)").fill("1.5");
  await dlg.getByLabel("Live load", { exact: true }).fill("2.4");
  await dlg.getByRole("radio", { name: "Fixed" }).check();
  await dlg.getByRole("button", { name: "OK" }).click();
  await expect(dlg).toHaveCount(0);

  const m = await page.evaluate(() => window.__osab!.state().model);
  expect(m.gui!.grid!.stories.map((s) => s.z)).toEqual([0, 4, 7]);
  expect(m.materials.find((x) => x.id === "Steel")!.E).toBe(210e6);
  const of = (sec: string) => m.frames.filter((f) => f.section === sec);
  // Columns: 9 per story; beams: 12 per story on the grid lines; secondary beams at 3 m at most: two per bay in
  // four bays; floors: one per bay. Secondary beams use the beam section too, so beams are 24 + 16.
  expect(of("SteelCol")).toHaveLength(18);
  expect(of("SteelBm")).toHaveLength(24 + 16);
  expect(m.areas).toHaveLength(8);
  expect(m.areas.every((a) => a.section === "Deck1")).toBe(true);
  // Perimeter moment frames: the inner grid lines' beams and the secondary beams are pinned.
  const pinned = m.frames.filter((f) => f.releases?.i?.includes("M3"));
  expect(pinned).toHaveLength(2 * 4 + 16);
  expect(m.supports).toHaveLength(9);
  expect(m.supports.every((s) => s.fix === "fixed")).toBe(true);
  expect(m.diaphragms![0].semi_rigid).toBeUndefined();
  const dead = m.load_patterns.find((p) => p.id === "Dead")!;
  expect(dead.area_loads).toHaveLength(8);
  expect(dead.area_loads[0]).toMatchObject({ dir: "Z", q: -1.5 });

  // Again with the saved defaults: a flat slab with perimeter beams, analysed.
  await menu(page, "File", "New Model");
  await page.getByRole("button", { name: "Don't Save" }).click({ timeout: 2000 }).catch(() => {});
  await expect(dlg.getByRole("radio", { name: "Use saved user default settings" })).toBeChecked();
  await expect(dlg.getByText(/Saved: SI .*materials Metric/)).toBeVisible();
  await dlg.getByRole("button", { name: "OK" }).click();
  await dlg.getByRole("radio", { name: "Flat Slab with Perimeter Beams" }).click();
  await dlg.getByRole("button", { name: "OK" }).click();
  await dlg.getByLabel("Live load", { exact: true }).fill("2");
  await dlg.getByRole("button", { name: "OK" }).click();
  const n = await page.evaluate(() => window.__osab!.state().model);
  expect(n.frames.filter((f) => f.section === "ConcCol")).toHaveLength(16 * 4);
  expect(n.frames.filter((f) => f.section === "ConcBm")).toHaveLength(12 * 4);
  expect(n.areas).toHaveLength(9 * 4);
  await page.keyboard.press("F5");
  await expect(page.getByText(/Analysis complete\. Equilibrium check passed\./)).toBeVisible({ timeout: 60000 });
});

test("the Blank template has no grid lines", async ({ page }) => {
  await openApp(page);
  await menu(page, "File", "New Model");
  const dlg = page.getByRole("dialog");
  await dlg.getByRole("button", { name: "OK" }).click();
  await dlg.getByRole("radio", { name: "Blank" }).click();
  await dlg.getByRole("button", { name: "OK" }).click();
  const g = await page.evaluate(() => window.__osab!.state().model.gui!.grid!);
  expect(g.x).toEqual([]);
  expect(g.y).toEqual([]);
  expect(g.stories).toHaveLength(5);
});

for (const name of ["Steel Deck", "Staggered Truss", "Flat Slab", "Waffle Slab", "Two-Way or Ribbed Slab"]) {
  test(`the ${name} template gives a model that analyses`, async ({ page }) => {
    await openApp(page);
    await menu(page, "File", "New Model");
    const dlg = page.getByRole("dialog");
    await dlg.getByRole("button", { name: "OK" }).click();
    await dlg.getByLabel("Number of grid lines in X").fill("3");
    await dlg.getByLabel("Number of grid lines in Y").fill("3");
    await dlg.getByLabel("Number of stories").fill("3");
    await dlg.getByRole("radio", { name, exact: true }).click();
    if (process.env.OSAB_SHOTS && name === "Steel Deck") await dlg.screenshot({ path: `${process.env.OSAB_SHOTS}/templates.png` });
    await dlg.getByRole("button", { name: "OK" }).click();
    if (name === "Two-Way or Ribbed Slab") await dlg.getByLabel("Ribs (one way)").check();
    if (process.env.OSAB_SHOTS && name === "Steel Deck") await dlg.screenshot({ path: `${process.env.OSAB_SHOTS}/steel-deck.png` });
    await dlg.getByLabel("Live load", { exact: true }).fill("2");
    await dlg.getByRole("button", { name: "OK" }).click();
    await expect(dlg).toHaveCount(0);
    expect((await page.evaluate(() => window.__osab!.state().model)).frames.length).toBeGreaterThan(20);
    await page.keyboard.press("F5");
    await expect(page.getByText(/Analysis complete\. Equilibrium check passed\./)).toBeVisible({ timeout: 90000 });
  });
}
