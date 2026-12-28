// Phase 4's small building B54 (the usual defaults on: self-weight, automatic end offsets, meshed floors and
// walls, mass source and modal case; plus diaphragms, pinned beams, cracked modifiers, a core wall,
// combinations): opened, run, and every benchmark value compared - displacements, reactions, frame and shell
// forces, periods, mass ratios and mode shapes.

import { expect, test } from "@playwright/test";

import { bench, chooseTables, openApp, comparePublic } from "./helpers";

test("small building B54 matches every benchmark value", async ({ page }) => {
  test.setTimeout(120_000);
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "b54.json"), bench("b54_small_building", "model.json"));
  await page.keyboard.press("F5");
  await expect(page.getByText("Analysis complete. Equilibrium check passed.")).toBeVisible({ timeout: 60_000 });
  expect(await comparePublic(page, "b54_small_building")).toBeGreaterThan(0);
  // The modal tables list the nine modes.
  await page.getByRole("button", { name: "Tables" }).click();
  await chooseTables(page, ["Modal Periods"]);
  await expect(page.getByTestId("table-modalPeriods").locator("tbody tr")).toHaveCount(9);
  // A long table (frame forces of every case) draws only the rows in view; scrolling brings the rest.
  const dlg = page.getByRole("dialog");
  await dlg.getByRole("button", { name: "Choose Tables…" }).click();
  await chooseTables(page, ["Frame Forces"]);
  const forces = page.getByTestId("table-forces");
  await expect(forces.locator("tbody tr").first()).toBeVisible();
  const total = Number((await dlg.getByText(/^\d+ rows$/).textContent())!.split(" ")[0]);
  // 4242 rows at the frames' output stations (beams at most 0.5 m apart, columns 3).
  expect(total).toBeGreaterThan(3000);
  expect(await forces.locator("tbody tr:not(.spacer)").count()).toBeLessThan(200);
  await dlg.locator(".table-wrap").evaluate((el) => el.scrollTo({ top: el.scrollHeight }));
  await expect(forces.locator("tbody tr:not(.spacer)").last()).toBeInViewport();
  expect(await forces.locator("tbody tr:not(.spacer)").count()).toBeLessThan(200);
});
