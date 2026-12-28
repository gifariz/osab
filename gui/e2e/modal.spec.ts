// Modal analysis by clicking: B52 is opened without its joint masses, they are assigned through Assign >
// Joint Masses, and every reference period, mass ratio and mode shape value is compared; the mode shape view
// and the modal tables are used. B53 is opened without its mass source, which Define > Mass Sources sets,
// and every benchmark value is compared; B72's modal case is turned to Ritz vectors in Define > Load Cases.

import { expect, test, type Page } from "@playwright/test";

import { bench, clickAt, fill, menu, type Vec3, chooseTables, openApp, elevation, comparePublic } from "./helpers";

async function masses(page: Page, points: Vec3[], values: Partial<Record<"UX" | "UY" | "RZ", string>>) {
  for (const p of points) await clickAt(page, p);
  expect((await page.evaluate(() => window.__osab!.state().selection.nodes)).length).toBe(points.length);
  await menu(page, "Assign", "Joint Masses");
  for (const [d, v] of Object.entries(values)) await fill(page, `Mass ${d}`, v);
  await page.getByRole("dialog").getByRole("button", { name: "OK", exact: true }).click();
  await page.keyboard.press("Escape");
}

type Mass = { node: string } & Record<string, number>;
const sorted = (list: Mass[]) => [...list].sort((a, b) => a.node.localeCompare(b.node));

test("modal case B52 with joint masses by clicking matches the benchmark values", async ({ page }) => {
  await openApp(page);
  const model = bench("b52_modal_hand", "model.json");
  const plain = structuredClone(model);
  delete plain.masses;
  await page.evaluate((m) => window.__osab!.open(m, "b52.json"), plain);

  // Elevation Y = 0: the column tip, the shear building's floors and two diaphragm joints; Y = 6: the third.
  await elevation(page, "X-Z");
  // Masses in kg and mass moments of inertia in t·m² (SI display units).
  await masses(page, [[0, 0, 4]], { UX: "10000", UY: "10000" });
  await masses(page, [[20, 0, 3], [20, 0, 6]], { UX: "20000", UY: "20000" });
  await masses(page, [[20, 0, 9]], { UX: "12000", UY: "12000" });
  await masses(page, [[40, 0, 3.5]], { UX: "15000", UY: "15000", RZ: "30" });
  await masses(page, [[48, 0, 3.5]], { UX: "15000", UY: "15000" });
  await page.keyboard.press("PageUp");
  await masses(page, [[48, 6, 3.5]], { UX: "8000", UY: "8000" });
  const got = await page.evaluate(() => window.__osab!.state().model.masses ?? []);
  expect(sorted(got as Mass[])).toEqual(sorted(model.masses));

  await page.keyboard.press("F5");
  await expect(page.getByText("Analysis complete. Equilibrium check passed.")).toBeVisible();
  expect(await comparePublic(page, "b52_modal_hand")).toBeGreaterThan(0);

  // Display > Mode Shape: mode 3, still; then the modal tables.
  await menu(page, "Display", "Mode Shape");
  await page.getByLabel("Mode shown").selectOption("3");
  await page.getByLabel("Animate").uncheck();
  const display = await page.evaluate(() => window.__osab!.state().display);
  expect([display.mode, display.modeNumber, display.animate]).toEqual(["modes", 3, false]);
  if (process.env.OSAB_SHOTS) await page.screenshot({ path: `${process.env.OSAB_SHOTS}/mode-3.png` });
  await menu(page, "Display", "Tables");
  await chooseTables(page, ["Modal Periods", "Modal Mass Ratios"]);
  await expect(page.getByTestId("table-modalPeriods").locator("tbody tr")).toHaveCount(11);
  await expect(page.getByTestId("table-modalPeriods").locator("tbody tr").first()).toContainText("0.547");
  await page.getByRole("dialog").getByRole("button", { name: "Modal Mass Ratios", exact: true }).click();
  await expect(page.getByTestId("table-modalRatios").locator("tbody tr")).toHaveCount(11);
});

test("mass source of B53 set in the dialog matches the benchmark values", async ({ page }) => {
  await openApp(page);
  const model = bench("b53_modal_building", "model.json");
  const plain = structuredClone(model);
  delete plain.mass_source;
  await page.evaluate((m) => window.__osab!.open(m, "b53.json"), plain);

  // Define > Mass Sources: the default source, its load pattern added.
  await menu(page, "Define", "Mass Sources");
  const dlg = page.getByRole("dialog");
  await expect(dlg.getByLabel("Lump lateral mass at story levels")).toBeChecked();
  await dlg.getByRole("button", { name: "Add load pattern" }).click();
  await dlg.getByLabel("Mass load pattern 1").selectOption("SDL");
  await fill(page, "Mass scale 1", "1");
  await dlg.getByRole("button", { name: "Apply", exact: true }).click();
  await dlg.getByRole("button", { name: "Close", exact: true }).click();
  // The modal case is the file's: 12 modes (Define > Load Cases).
  await menu(page, "Define", "Load Cases");
  await dlg.getByLabel("Load cases", { exact: true }).selectOption("Modal");
  await expect(dlg.getByLabel("Number of modes")).toHaveValue("12");
  await dlg.getByRole("button", { name: "Close", exact: true }).click();
  const m = await page.evaluate(() => window.__osab!.state().model);
  // The file names a load case (written before load patterns); the app keeps the pattern of that name.
  expect(m.mass_source).toEqual({ loads: model.mass_source.loads.map((l: { case: string; scale: number }) => ({ pattern: l.case, scale: l.scale })) });

  await page.keyboard.press("F5");
  await expect(page.getByText("Analysis complete. Equilibrium check passed.")).toBeVisible();
  expect(await comparePublic(page, "b53_modal_building")).toBeGreaterThan(0);
});

test("B72: a Ritz modal case set in the dialog matches the benchmark values; load participation table", async ({ page }) => {
  await openApp(page);
  const model = bench("b72_ritz_partial", "model.json");
  const plain = structuredClone(model);
  plain.modal = { id: "Modal", modes: 12 };
  await page.evaluate((m) => window.__osab!.open(m, "b72.json"), plain);

  // Define > Load Cases: the modal case turned to Ritz vectors.
  await menu(page, "Define", "Load Cases");
  const dlg = page.getByRole("dialog");
  await dlg.getByLabel("Load cases", { exact: true }).selectOption("Modal");
  await dlg.getByLabel("Vectors", { exact: true }).selectOption("ritz");
  await fill(page, "Number of modes", "5");
  // The default starts are UX, UY, UZ; put UZ first, then move it back to the end.
  await dlg.getByLabel("Starting load 1", { exact: true }).selectOption("UZ");
  await dlg.getByLabel("Starting load 3", { exact: true }).selectOption("UX");
  await dlg.getByRole("button", { name: "Move starting load 1 down" }).click();
  await dlg.getByRole("button", { name: "Move starting load 2 down" }).click();
  await dlg.getByLabel("Starting load 1", { exact: true }).selectOption("UX");
  await dlg.getByLabel("Starting load 2", { exact: true }).selectOption("UY");
  await dlg.getByRole("button", { name: "Apply", exact: true }).click();
  await dlg.getByRole("button", { name: "Close", exact: true }).click();
  expect(await page.evaluate(() => window.__osab!.state().model.modal)).toEqual(model.modal);

  await page.keyboard.press("F5");
  await expect(page.getByText("Analysis complete. Equilibrium check passed.")).toBeVisible();

  await menu(page, "Display", "Tables");
  await chooseTables(page, ["Modal Periods", "Modal Load Participation Ratios"]);
  await expect(page.getByTestId("table-modalPeriods").locator("tbody tr")).toHaveCount(5);
  await page.getByRole("dialog").getByRole("button", { name: "Modal Load Participation Ratios", exact: true }).click();
  const rows = page.getByTestId("table-modalLoadParticipation").locator("tbody tr");
  await expect(rows).toHaveCount(3);
  // The first vector of each acceleration is its whole static response: 100 % static.
  await expect(rows.first()).toContainText("100");
});
