// Results on demand: a run hands the window every case's name and checks, and the values of a case are
// fetched when a view or table shows it; only a few cases keep their values at once. B26 (three load
// cases, ten combinations, seven of them with a maximum and a minimum) still matches the reference values case by case.

import { readFileSync } from "node:fs";

import { expect, test } from "@playwright/test";

import { bench, menu, chooseTables, openApp, comparePublic } from "./helpers";

test("a case's values are fetched when it is shown; B26 matches the reference values", async ({ page }) => {
  await openApp(page);
  await page.waitForFunction(() => window.__osab !== undefined);
  await page.evaluate((m) => window.__osab!.open(m, "b26.json"), bench("b26_load_combinations", "model.json"));
  await page.keyboard.press("F5");
  await expect(page.getByRole("status")).toContainText("Analysis complete");
  const loaded = () =>
    page.evaluate(() =>
      window.__osab!.state().results!.cases.map((c) => (c.step ? `${c.id}|${c.step}` : c.id) + (c.pending ? "" : "*")),
    );
  // Only the case shown (the first) has its values; the others have their names and checks.
  await expect.poll(loaded).toEqual(["DEAD*", "LIVE", "WIND", "ULS1", "ULS2", "ULS3", "ENV|max", "ENV|min", "ENVL|max", "ENVL|min",
    ...["SRSS1", "SRSS2", "SRSSL", "SRSSE", "SRSSN"].flatMap((c) => [`${c}|max`, `${c}|min`]),
  ]);
  const s = await page.evaluate(() => window.__osab!.state().results!.cases.map((c) => !!c.equilibrium));
  expect(s.slice(0, 6)).toEqual([true, true, true, true, true, true]);

  // Another case in the side panel, then two in the tables: each is fetched; at most four stay loaded.
  await page.getByLabel("Results load case").selectOption("ULS2");
  await expect.poll(async () => (await loaded()).filter((c) => c.endsWith("*"))).toEqual(["DEAD*", "ULS2*"]);
  // The tables read the chosen cases on OK, in their own copy: the window's loaded cases stay as they are.
  await menu(page, "Display", "Tables");
  await chooseTables(page, ["Joint Displacements", "Frame Forces"], ["WIND", "ENV|min", "ULS3"]);
  const dialog = page.getByRole("dialog");
  const disp = dialog.getByTestId("table-displacements");
  const joints = await page.evaluate(() => window.__osab!.state().model.nodes.length);
  await expect(disp.locator("tbody tr")).toHaveCount(3 * joints);
  for (const c of ["WIND", "ENV", "ULS3"]) await expect(disp).toContainText(c);
  // ENV has a Max and a Min: a Step column next to the case.
  await expect(disp.locator("thead")).toContainText("Step");
  await expect(disp.locator("tbody tr").filter({ hasText: /^ENVMin/ }).first()).toBeVisible();
  expect((await loaded()).filter((c) => c.endsWith("*"))).toEqual(["DEAD*", "ULS2*"]);
  // Sorting by UX, then filtering it: the column's numbers in order, the filtered rows only.
  await dialog.getByRole("button", { name: /^UX/ }).click();
  await expect(dialog.getByRole("columnheader", { name: /^UX/ }).first()).toHaveAttribute("aria-sort", "ascending");
  // UX is the fourth column: Case, Step, Joint, UX.
  const ux = async () => (await disp.locator("tbody tr td:nth-child(4)").allTextContents()).map(Number);
  const up = await ux();
  expect(up).toEqual([...up].sort((a, b) => a - b));
  await dialog.getByRole("button", { name: /^UX/ }).click();
  const down = await ux();
  expect(down).toEqual([...up].reverse());
  await dialog.getByLabel(/^Filter UX/).fill("> 0");
  expect((await ux()).every((v) => v > 0)).toBe(true);
  await dialog.getByRole("button", { name: "Frame Forces" }).click();
  await expect(dialog.getByTestId("table-forces").locator("tbody tr").first()).toBeVisible();
  // Export: every chosen table to one workbook (a sheet each), the table shown as CSV.
  const [xlsx] = await Promise.all([page.waitForEvent("download"), dialog.getByRole("button", { name: "Export to Excel…" }).click()]);
  expect(xlsx.suggestedFilename()).toBe("b26 tables.xlsx");
  const book = readFileSync(await xlsx.path());
  expect(book.subarray(0, 2).toString()).toBe("PK");
  const text = book.toString("latin1");
  expect(text).toContain('<sheet name="Joint Displacements" sheetId="1"');
  expect(text).toContain('<sheet name="Frame Forces" sheetId="2"');
  expect(text).toContain("TABLE: Joint Displacements");
  const [csv] = await Promise.all([page.waitForEvent("download"), dialog.getByRole("button", { name: "Save as CSV…" }).click()]);
  expect(csv.suggestedFilename()).toBe("b26 Frame Forces.csv");
  const lines = readFileSync(await csv.path(), "utf8").split("\n");
  expect(lines[0].startsWith('﻿"Case","Step","Frame","Station (m)"')).toBe(true);
  await dialog.getByRole("button", { name: "Close", exact: true }).click();

  // Every case, fetched one by one, still matches the reference values.
  expect(await comparePublic(page, "b26_load_combinations")).toBeGreaterThan(0);
});
