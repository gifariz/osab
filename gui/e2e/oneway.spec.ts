// One-way load distribution by clicking: B56 is opened without the option, Define > Area Sections switches
// it on for its Membrane section (the box shows for Membrane only), and every reference value is compared.

import { expect, test } from "@playwright/test";

import { bench, menu, openApp, comparePublic } from "./helpers";

test("one-way Membrane floors B56 by clicking match the reference values", async ({ page }) => {
  await openApp(page);
  const model = bench("b56_one_way_floors", "model.json");
  const off = structuredClone(model);
  for (const s of off.area_sections) delete s.one_way;
  await page.evaluate((m) => window.__osab!.open(m, "b56.json"), off);

  await menu(page, "Define", "Area Sections");
  const dlg = page.getByRole("dialog");
  await dlg.getByLabel("Area Sections", { exact: true }).selectOption("WALL");
  // Shown for every section, so it is easy to find, but greyed out unless the section is Membrane.
  await expect(dlg.getByLabel("Use special one-way load distribution")).toBeDisabled();
  await dlg.getByLabel("Area Sections", { exact: true }).selectOption("PLANK");
  const box = dlg.getByLabel("Use special one-way load distribution");
  await expect(box).not.toBeChecked();
  await box.check();
  if (process.env.OSAB_SHOTS) await page.screenshot({ path: `${process.env.OSAB_SHOTS}/one-way.png` });
  await dlg.getByRole("button", { name: "Apply", exact: true }).click();
  await dlg.getByRole("button", { name: "Close", exact: true }).click();
  const m = await page.evaluate(() => window.__osab!.state().model);
  expect(m.area_sections.find((s) => s.id === "PLANK")!.one_way).toBe(true);

  await page.keyboard.press("F5");
  await expect(page.getByText("Analysis complete. Equilibrium check passed.")).toBeVisible();
  expect(await comparePublic(page, "b56_one_way_floors")).toBeGreaterThan(0);
});
