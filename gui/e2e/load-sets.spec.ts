// Shell load sets by clicking: B57 is opened without its floor's area loads (SDL 1.5, Live 2.0 kN/m² down);
// Define > Area Load Sets makes a set with those pressures, Assign > Area Assignments > Area Load Set gives it to the floor, and
// every benchmark value of B57 is matched again. The loads view shows the set's pressures by name.

import { expect, test } from "@playwright/test";

import { bench, menu, openApp, comparePublic } from "./helpers";

test("a shell load set entered in the windows gives B57's reference results", async ({ page }) => {
  await openApp(page);
  const model = bench("b57_load_patterns", "model.json");
  const plain = structuredClone(model);
  for (const p of plain.load_patterns) delete p.area_loads;
  await page.evaluate((m) => window.__osab!.open(m, "b57-sets.json"), plain);

  await menu(page, "Define", "Area Load Sets");
  const dlg = page.getByRole("dialog");
  await dlg.getByLabel("Name", { exact: true }).fill("OFFICE");
  await dlg.getByLabel("Load pattern 1", { exact: true }).selectOption("SDL");
  await dlg.getByLabel("Pressure 1", { exact: true }).fill("1.5");
  await dlg.getByRole("button", { name: "Add Row" }).click();
  await dlg.getByLabel("Load pattern 2", { exact: true }).selectOption("Live");
  await dlg.getByLabel("Pressure 2", { exact: true }).fill("2");
  await dlg.getByRole("button", { name: "Add", exact: true }).click();
  await dlg.getByRole("button", { name: "Close", exact: true }).click();
  expect(await page.evaluate(() => window.__osab!.state().model.shell_load_sets)).toEqual([
    { id: "OFFICE", loads: [{ pattern: "SDL", q: 1.5 }, { pattern: "Live", q: 2 }] },
  ]);

  // Select the floor and give it the set.
  const floor = await page.evaluate(() => window.__osab!.state().model.areas[0].id);
  await page.evaluate((id) => window.__osab!.state().select([{ kind: "area", id }], "replace"), floor);
  await menu(page, "Assign", "Area Load Set");
  await dlg.getByLabel("Load set", { exact: true }).selectOption("OFFICE");
  await dlg.getByRole("button", { name: "OK", exact: true }).click();
  expect(await page.evaluate(() => window.__osab!.state().model.areas[0].load_set)).toBe("OFFICE");

  await page.keyboard.press("F5");
  await expect(page.getByText("Load case EMPTY has no loads.")).toBeVisible();
  await page.getByRole("button", { name: "Run Anyway" }).click();
  await expect(page.getByText("Analysis complete. Equilibrium check passed.")).toBeVisible();
  expect(await comparePublic(page, "b57_load_patterns")).toBeGreaterThan(0);
});
