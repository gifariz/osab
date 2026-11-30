// Pier and spandrel forces by clicking (docs/phases/PIER_SPANDREL_PLAN.md): B67's wall with a door and a
// header, its labels made in Define > Pier Labels / Spandrel Labels and given to the selected areas,
// shown on the objects, then every reference value compared and the new tables read.

import { expect, test, type Page } from "@playwright/test";

import { bench as benchFile, chooseTables, compareResults, fill, menu, openApp } from "./helpers";

const bench = (f: string) => benchFile("b67_pier_spandrel", f);

const select = (page: Page, areas: string[]) =>
  page.evaluate((ids) => window.__osab!.state().select(ids.map((id) => ({ kind: "area" as const, id })), "replace"), areas);

test("B67: pier and spandrel labels made and given by clicking; forces match the reference values; tables", async ({ page }) => {
  await openApp(page);
  await page.waitForFunction(() => window.__osab !== undefined);
  const model = bench("model.json");
  for (const a of model.areas) {
    delete a.pier;
    delete a.spandrel;
  }
  delete model.pier_labels;
  delete model.spandrel_labels;
  await page.evaluate((m) => window.__osab!.open(m, "b67.json"), model);

  // Define > Pier Labels: P, given to the wall and the header.
  await menu(page, "Define", "Pier Labels");
  const dlg = page.getByRole("dialog");
  await fill(page, "Name", "P");
  await dlg.getByRole("button", { name: "Add", exact: true }).click();
  await expect(dlg.getByRole("heading", { name: "Pier label P" })).toBeVisible();
  await expect(dlg.getByRole("button", { name: "Give to selected frames and areas" })).toBeDisabled();
  await dlg.getByRole("button", { name: "Close", exact: true }).click();
  await select(page, ["A", "H"]);
  await menu(page, "Assign", "Pier Label");
  await dlg.getByRole("button", { name: "Give to selected frames and areas" }).click();
  await expect(dlg.getByTestId("label-users")).toHaveText("Frames and areas with this label: 2");
  await dlg.getByRole("button", { name: "Close", exact: true }).click();

  // Spandrel S on the header only; a second label made and deleted again.
  await select(page, ["H"]);
  await menu(page, "Assign", "Spandrel Label");
  await dlg.getByRole("button", { name: "Add New…" }).click();
  await fill(page, "Name", "S");
  await dlg.getByRole("button", { name: "Add", exact: true }).click();
  await dlg.getByRole("button", { name: "Give to selected frames and areas" }).click();
  await dlg.getByRole("button", { name: "Add New…" }).click();
  await fill(page, "Name", "S2");
  await dlg.getByRole("button", { name: "Add", exact: true }).click();
  await dlg.getByRole("button", { name: "Delete" }).click();
  await dlg.getByRole("button", { name: "Close", exact: true }).click();
  const state = () => page.evaluate(() => window.__osab!.state().model);
  const m = await state();
  expect(m.pier_labels).toEqual([{ id: "P", color: expect.any(String) }]);
  expect(m.spandrel_labels).toEqual([{ id: "S", color: expect.any(String) }]);
  expect(m.areas.map((a) => [a.id, a.pier ?? null, a.spandrel ?? null])).toEqual([
    ["A", "P", null],
    ["O", null, null],
    ["H", "P", "S"],
  ]);

  // The labels on the objects (Set Display Options, Object Assignments).
  await page.locator("[data-testid=viewport]").click({ position: { x: 5, y: 5 } });
  await page.keyboard.press("Control+w");
  const vo = page.getByRole("dialog", { name: "Set Display Options" });
  await vo.getByRole("tab", { name: "Object Assignments" }).click();
  const areas = vo.getByRole("group", { name: "Areas" });
  await areas.getByLabel("Pier labels").check();
  await areas.getByLabel("Spandrel labels").check();
  await vo.getByRole("button", { name: "OK" }).click();
  await expect.poll(async () => (await page.locator(".lbl-elem").allTextContents()).sort()).toEqual(["Pier P", "Pier P\nSpandrel S"]);

  await page.keyboard.press("F5");
  await expect(page.getByRole("status")).toContainText("Analysis complete");
  expect(await compareResults(page, bench("hand.json").values)).toBe(84);

  // Tables: the label definitions and assignments, Pier Forces and Spandrel Forces of case L.
  await menu(page, "Display", "Tables");
  await chooseTables(page, ["Pier Label Definitions", "Pier and Spandrel Label Assignments", "Piers and Spandrels"], ["L"]);
  const tables = page.getByRole("dialog", { name: "Tables", exact: true });
  await expect(tables.getByTestId("table-pierLabels").locator("tbody tr")).toHaveCount(1);
  await tables.getByRole("button", { name: "Pier and Spandrel Label Assignments" }).click();
  await expect(tables.getByTestId("table-wallLabelAssignments").locator("tbody tr")).toHaveCount(2);
  await tables.getByRole("button", { name: "Pier Forces" }).click();
  const piers = tables.getByTestId("table-pierForces").locator("tbody tr");
  await expect(piers).toHaveCount(2);
  await expect(piers.first()).toContainText("Top");
  await expect(tables.getByText(/about the cut's centroid/)).toBeAttached();
  await tables.getByRole("button", { name: "Spandrel Forces" }).click();
  await expect(tables.getByTestId("table-spandrelForces").locator("tbody tr")).toHaveCount(2);
  await tables.getByRole("button", { name: "Pier Section Properties" }).click();
  await expect(tables.getByTestId("table-pierSections").locator("tbody tr")).toHaveCount(1);
});
