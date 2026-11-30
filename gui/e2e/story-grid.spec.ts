// Stories and grid in one window (ROADMAP 19t): the grid as tables (name, ordinate or spacing, visible, bubble
// end), lines added, deleted and sorted, a preview; reference planes join the Plan list.

import { expect, test } from "@playwright/test";

import { fill, menu, openApp, newModelSteps } from "./helpers";

test("the grid as tables: spacings, a line added and deleted, sorted, hidden, its bubble moved; reference planes", async ({ page }) => {
  await openApp(page);
  await menu(page, "File", "New Model");
  await newModelSteps(page);
  await fill(page, "X grid spacings", "6, 6");
  await fill(page, "Y grid spacings", "5");
  await fill(page, "Story heights", "4, 3");
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  const grid = () => page.evaluate(() => window.__osab!.state().model.gui!.grid!);

  await menu(page, "Edit", "Edit Grid");
  const dlg = page.getByRole("dialog", { name: "Stories and Grid" });
  await expect(dlg.getByRole("img", { name: "Grid preview" })).toBeVisible();
  await expect(dlg.getByLabel("X line 3 value")).toHaveValue("12");
  // As spacings: the first line keeps its ordinate, the others the distance from the line before.
  await dlg.getByRole("radio", { name: "Spacings" }).check();
  await expect(dlg.getByLabel("X line 1 value")).toHaveValue("0");
  await expect(dlg.getByLabel("X line 3 value")).toHaveValue("6");
  await dlg.getByLabel("X line 3 value").fill("8");
  // A new X line: the next letter, one more spacing on; then deleted again.
  await dlg.getByRole("button", { name: "Add X Line" }).click();
  await expect(dlg.getByLabel("X line 4 name")).toHaveValue("D");
  await expect(dlg.getByLabel("X line 4 value")).toHaveValue("8");
  await dlg.getByRole("button", { name: "Delete grid line D" }).click();
  await expect(dlg.getByLabel("X line 4 name")).toHaveCount(0);
  // Back to ordinates: C is at 14.
  await dlg.getByRole("radio", { name: "Ordinates" }).check();
  await expect(dlg.getByLabel("X line 3 value")).toHaveValue("14");
  // Line B hidden; line 1's bubble at its high end.
  await dlg.getByLabel("X line 2 visible").uncheck();
  await dlg.getByLabel("Y line 1 bubble").selectOption("end");
  // A reference plane at 2 m.
  await dlg.getByRole("button", { name: "Add Reference Plane" }).click();
  await dlg.getByLabel("Reference plane 1 name").fill("MEZZ");
  await dlg.getByLabel("Reference plane 1 Z").fill("2");
  if (process.env.OSAB_SHOTS) await dlg.screenshot({ path: `${process.env.OSAB_SHOTS}/stories-grid.png` });
  await dlg.getByRole("button", { name: "OK" }).click();
  await expect(dlg).toHaveCount(0);
  let g = await grid();
  expect(g.x.map((l) => [l.label, l.coord, l.visible ?? true])).toEqual([["A", 0, true], ["B", 6, false], ["C", 14, true]]);
  expect(g.y[0].bubble).toBe("end");
  expect(g.planes).toEqual([{ label: "MEZZ", z: 2 }]);
  expect(g.stories.map((s) => s.z)).toEqual([0, 4, 7]);

  // The plane is in the Plan list, between the base and Story1.
  await page.getByRole("button", { name: "Choose a story" }).click();
  const plans = page.getByRole("menu", { name: "Plan views" });
  await expect(plans.getByRole("menuitemradio")).toHaveCount(4);
  await plans.getByRole("menuitemradio", { name: /MEZZ/ }).click();
  expect(await page.evaluate(() => window.__osab!.state().view)).toEqual({ kind: "plan", at: 2 });
  await expect(page.getByText("Plan View - MEZZ")).toBeVisible();

  // Sorting puts lines in order; two lines named alike are refused.
  await menu(page, "Edit", "Edit Grid");
  await dlg.getByLabel("X line 1 value").fill("20");
  await dlg.getByRole("button", { name: "Sort X Lines" }).click();
  await expect(dlg.getByLabel("X line 1 name")).toHaveValue("B");
  await expect(dlg.getByLabel("X line 3 name")).toHaveValue("A");
  await dlg.getByLabel("X line 1 name").fill("C");
  await dlg.getByRole("button", { name: "OK" }).click();
  await expect(dlg.getByText("Grid line name C is used twice.")).toBeVisible();
  await dlg.getByRole("button", { name: "Cancel" }).click();
  g = await grid();
  expect(g.x.map((l) => l.coord)).toEqual([0, 6, 14]);
});
