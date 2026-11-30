// Phase 3b step 8: an L-shaped floor polygon with an opening, drawn by clicking, auto-meshed and run;
// the analysis mesh shown before the run, mesh settings, Select > Object Type, View > Show Object Types
// and the mesh tables. (The full comparison of such a floor is the step 10 click test.)

import { expect, test } from "@playwright/test";

import { bench, clickAt, fill, menu, noSelfWeight, type Vec3, chooseTables, openApp, comparePublic } from "./helpers";

const state = (page: import("@playwright/test").Page) => page.evaluate(() => window.__osab!.state());

test("draw an L-shaped floor with an opening, mesh it and run", async ({ page }) => {
  await openApp(page);
  // The checks below add up the applied load only.
  await noSelfWeight(page);
  // The new model's plan at the 4 m story: an L-shaped floor (six corners), closed on its first corner.
  await page.getByRole("button", { name: "Plan" }).click();
  await page.getByRole("button", { name: "▱ Area" }).click();
  const L: Vec3[] = [[0, 0, 4], [6, 0, 4], [6, 3, 4], [3, 3, 4], [3, 6, 4], [0, 6, 4]];
  for (const p of L) await clickAt(page, p);
  await clickAt(page, L[0]);
  let m = (await state(page)).model;
  expect(m.areas.map((a) => [a.id, a.nodes.length])).toEqual([["A1", 6]]);

  // An opening (Draw Area, section list on Opening), finished with Enter.
  await page.getByLabel("Draw area section").selectOption({ label: "Opening" });
  for (const p of [[1, 1, 4], [2, 1, 4], [2, 2, 4], [1, 2, 4]] as Vec3[]) await clickAt(page, p);
  await page.keyboard.press("Enter");
  await page.keyboard.press("Escape");
  m = (await state(page)).model;
  expect(m.areas[1]).toMatchObject({ id: "A2", section: "", opening: true });

  // Every joint fixed; 5 kN/m² on the floor.
  await page.keyboard.press("Control+a");
  await menu(page, "Assign", "Joint Restraints");
  await page.getByRole("dialog").getByRole("button", { name: "Fixed" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  await page.keyboard.press("Escape");
  await clickAt(page, [1, 4.5, 4]);
  await menu(page, "Assign", "Area Loads");
  await page.getByRole("dialog").getByLabel("Load direction").selectOption("G");
  await fill(page, "Load q", "5");
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  expect((await state(page)).model.load_patterns[0].area_loads).toEqual([{ area: "A1", dir: "Z", q: -5 }]);

  // General mesh at 1 m, shown before running: finer near the opening and the re-entrant corner by
  // default (grading); without it, fewer elements.
  const finer = "Finer near openings and re-entrant corners (irregular regions only)";
  const shells = async () => (await state(page)).meshView?.shells.length ?? 0;
  await menu(page, "Analyze", "Mesh Settings");
  await fill(page, "Maximum size, floors", "1");
  await expect(page.getByRole("dialog").getByLabel(finer)).toBeChecked();
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  expect((await state(page)).model.mesh).toEqual({ floor_size: 1 });
  await menu(page, "View", "Show Analysis Mesh");
  await expect.poll(shells).toBeGreaterThan(20);
  const graded = await shells();
  await menu(page, "Analyze", "Mesh Settings");
  await page.getByRole("dialog").getByLabel(finer).uncheck();
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  expect((await state(page)).model.mesh).toEqual({ floor_size: 1, refine: false });
  await expect.poll(shells).toBeLessThan(graded);

  // Rectangular mesh at 1 m (grading does not apply to it).
  await menu(page, "Analyze", "Mesh Settings");
  await page.getByRole("dialog").getByLabel(finer).check();
  await page.getByRole("dialog").getByLabel("Floor mesh").selectOption("rectangular");
  await expect(page.getByRole("dialog").getByLabel(finer)).toHaveCount(0);
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  expect((await state(page)).model.mesh).toEqual({ floor: "rectangular", floor_size: 1 });
  await expect.poll(async () => (await state(page)).meshView?.shells.length ?? 0).toBeGreaterThan(20);
  expect((await state(page)).meshView!.shells.every((el) => el.parent === "A1")).toBe(true);
  const n = (await state(page)).meshView!.shells.length;

  // Edit > Store Mesh keeps this mesh on A1: a finer mesh setting no longer changes it.
  await page.keyboard.press("Escape");
  await clickAt(page, [1, 4.5, 4]);
  await menu(page, "Edit", "Store Mesh");
  await expect.poll(async () => (await state(page)).model.areas[0].user_mesh?.elements.length ?? 0).toBe(n);
  await menu(page, "Analyze", "Mesh Settings");
  await fill(page, "Maximum size, floors", "0.5");
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  await expect.poll(async () => (await state(page)).meshView?.shells.length ?? 0).toBe(n);

  // Run: the floor's load (5 kN/m² on the floor less the opening) comes back in the reactions. Corners
  // clicked off the grid are rounded on screen (about 27 - 1 m²), so the area is the drawn one.
  await page.keyboard.press("F5");
  await expect(page.getByText("Analysis complete. Equilibrium check passed.")).toBeVisible();
  const s = await state(page);
  const r = (await page.evaluate(() => window.__osab!.allResults()))!;
  expect(r.mesh!.shells.length).toBeGreaterThan(20);
  const area = (id: string) => {
    const p = s.model.areas.find((a) => a.id === id)!.nodes.map((n) => s.model.nodes.find((x) => x.id === n)!);
    return Math.abs(p.reduce((sum, q, k) => sum + q.x * p[(k + 1) % p.length].y - p[(k + 1) % p.length].x * q.y, 0)) / 2;
  };
  expect(area("A1") - area("A2")).toBeCloseTo(26, 1);
  expect(r.cases[0].reactions.reduce((sum, x) => sum + x.fz, 0)).toBeCloseTo(5 * (area("A1") - area("A2")), 6);
  await menu(page, "Display", "Shell Forces");
  await menu(page, "Display", "Deformed Shape");

  // Select > Object Type adds the openings to the (cleared) selection; View > Set Display Options hides them.
  await page.keyboard.press("Escape");
  await menu(page, "Select", "Object Type");
  await page.getByRole("dialog").getByLabel("Openings").check();
  await page.getByRole("dialog").getByRole("button", { name: "Select", exact: true }).click();
  expect((await state(page)).selection.areas).toEqual(["A2"]);
  await menu(page, "View", "Set Display Options");
  await page.getByRole("dialog").getByLabel("Openings").uncheck();
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  expect((await state(page)).display.options.hiddenTypes).toEqual(["area:opening"]);

  // The mesh tables.
  await menu(page, "Display", "Tables");
  await chooseTables(page, ["Mesh Elements"]);
  await expect(page.getByTestId("table-meshElements").locator("tbody tr").first()).toContainText("A1");
});

test("plane grid B37 runs in the app and matches the reference values", async ({ page }) => {
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "b37.json"), bench("b37_plane_grid", "model.json"));
  expect(await page.evaluate(() => window.__osab!.state().model.dimension)).toBe("grid");
  await menu(page, "Analyze", "Analysis Options");
  await expect(page.getByRole("dialog").getByLabel(/Plane grid in X-Y/)).toBeChecked();
  await page.getByRole("dialog").getByRole("button", { name: "Cancel" }).click();
  await page.keyboard.press("F5");
  await expect(page.getByText("Analysis complete. Equilibrium check passed.")).toBeVisible();
  // Every reference joint displacement and reaction (the reference's plane grid: active DOFs UZ, RX, RY).
  expect(await comparePublic(page, "b37_plane_grid", {}, (v) => v.kind === "disp" || v.kind === "reaction")).toBeGreaterThan(0);
});
