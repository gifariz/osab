// Phase 2 acceptance: model and solve the B05 portal frame only by clicking, then compare the
// results with the reference values of tests/benchmarks/b05_portal_frame.

import { expect, test } from "@playwright/test";

import { bench as benchFile, clickAt, expandTree, fill, menu, addPattern, noSelfWeight, chooseTables, openApp, elevation, newModelSteps, comparePublic } from "./helpers";

const bench = (f: string) => benchFile("b05_portal_frame", f);

test("portal frame B05 by clicking matches the reference values", async ({ page }) => {
  await openApp(page);

  // New model: one 6 m bay, one frame line (Y empty), one 4 m story. Models are always 3D; B05 is
  // analysed as a plane frame (Analyze > Analysis Options), like the benchmark.
  await menu(page, "File", "New Model");
  await newModelSteps(page);
  await fill(page, "X grid spacings", "6");
  await fill(page, "Y grid spacings", "");
  await fill(page, "Story heights", "4");
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  await noSelfWeight(page);
  await elevation(page, "X-Z");
  await menu(page, "Analyze", "Analysis Options");
  await page.getByRole("dialog").getByLabel(/Plane frame in X-Z/).check();
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  expect(await page.evaluate(() => window.__osab!.state().model.dimension)).toBe("2D");

  // Sections COL and BEAM (general properties, as in B05), in SI display units: A in cm², I and J in cm⁴.
  await menu(page, "Define", "Frame Sections");
  const addSection = async (name: string, props: Record<string, string>) => {
    await page.getByRole("dialog").getByRole("button", { name: "Add New…" }).click();
    await fill(page, "Name", name);
    await page.getByRole("dialog").getByLabel("Section shape").selectOption("general");
    for (const [k, v] of Object.entries(props)) await fill(page, k, v);
    await page.getByRole("dialog").getByRole("button", { name: "Add", exact: true }).click();
  };
  await addSection("COL", { "Area A": "120", "I33 (about local 3, major)": "15000", "I22 (about local 2, minor)": "5000", "Torsion constant J": "200" });
  await addSection("BEAM", { "Area A": "80", "I33 (about local 3, major)": "25000", "I22 (about local 2, minor)": "4000", "Torsion constant J": "100" });
  await page.getByRole("dialog").getByRole("button", { name: "Close", exact: true }).click();

  // Load pattern WIND (and its case) next to DEAD.
  await addPattern(page, "WIND", "Wind");

  // Draw the columns and the beam on grid points. The right column is drawn top-down on
  // purpose: the end-order rule must still make its lower joint end i.
  await page.getByRole("button", { name: "╱ Frame" }).click();
  await page.getByLabel("Draw section").selectOption("COL");
  await clickAt(page, [0, 0, 0]);
  await clickAt(page, [0, 0, 4]);
  await page.keyboard.press("Enter");
  await page.getByLabel("Draw section").selectOption("BEAM");
  await clickAt(page, [6, 0, 4]);
  await clickAt(page, [0, 0, 4]);
  await page.keyboard.press("Enter");
  await page.getByLabel("Draw section").selectOption("COL");
  await clickAt(page, [6, 0, 4]);
  await clickAt(page, [6, 0, 0]);
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");

  const model = await page.evaluate(() => window.__osab!.state().model);
  expect(model.frames.map((e) => [e.id, e.section, ...e.nodes])).toEqual([
    ["M1", "COL", "1", "2"],
    ["M2", "BEAM", "2", "3"],
    ["M3", "COL", "4", "3"],
  ]);
  expect(model.frames.map((e) => e.label)).toEqual(["C1", "B1", "C2"]);

  // Fixed supports at the base joints.
  await clickAt(page, [0, 0, 0]);
  await clickAt(page, [6, 0, 0]);
  await menu(page, "Assign", "Joint Restraints");
  await page.getByRole("dialog").getByRole("button", { name: "Fixed" }).click();
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  await page.keyboard.press("Escape");

  // DEAD: 15 kN/m gravity on the beam.
  await clickAt(page, [3, 0, 4]);
  await menu(page, "Assign", "Frame Loads");
  await page.getByRole("dialog").getByLabel("Load pattern").selectOption("DEAD");
  await page.getByRole("dialog").getByLabel("Load direction").selectOption("G");
  await fill(page, "Load w", "15");
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  await page.keyboard.press("Escape");

  // WIND: 10 kN at the top left joint.
  await clickAt(page, [0, 0, 4]);
  await menu(page, "Assign", "Joint Loads");
  await page.getByRole("dialog").getByLabel("Load pattern").selectOption("WIND");
  await fill(page, "FX", "10");
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  await page.keyboard.press("Escape");

  // The model is B05: same joints, sections, supports and loads.
  const b05 = bench("model.json");
  const m = await page.evaluate(() => window.__osab!.state().model);
  expect(m.nodes.map((n) => [n.id, n.x, n.y, n.z])).toEqual(b05.nodes.map((n: { id: string; x: number; y: number; z: number }) => [n.id, n.x, n.y, n.z]));
  expect(m.supports).toEqual([
    { node: "1", fix: "fixed" },
    { node: "4", fix: "fixed" },
  ]);
  expect(m.load_patterns).toEqual([
    { id: "DEAD", type: "dead", node_loads: [], frame_loads: [{ type: "uniform", frame: "M2", dir: "Z", w: -15 }], area_loads: [] },
    { id: "WIND", type: "wind", node_loads: [{ node: "2", fx: 10 }], frame_loads: [], area_loads: [] },
  ]);
  expect(m.load_cases).toEqual([
    { id: "DEAD", loads: [{ pattern: "DEAD", scale: 1 }] },
    { id: "WIND", loads: [{ pattern: "WIND", scale: 1 }] },
  ]);

  // Run (F5) and show results.
  await page.keyboard.press("F5");
  await expect(page.getByRole("status")).toContainText("Analysis complete. Equilibrium check passed.");

  // Every reference value of B05 within 0.1% (same rule as `osab bench`).
  const elementId: Record<string, string> = { "1": "M1", "2": "M2", "3": "M3" };
  expect(await comparePublic(page, "b05_portal_frame", { node: (id) => id, element: (id) => elementId[id] })).toBeGreaterThan(0);

  // Results on screen: deformed shape, diagrams, member panel, tables.
  await page.keyboard.press("F7");
  await clickAt(page, [3, 0, 4]);
  await expect(page.getByTestId("member-panel")).toContainText("M2 — DEAD");
  await page.screenshot({ path: "test-results/portal-forces.png" });
  await page.keyboard.press("Control+t");
  await chooseTables(page, ["Joint Reactions"]);
  await expect(page.getByTestId("table-reactions")).toContainText("10.7893");
});

test("draws off the grid in an elevation, rounded to the snap step", async ({ page }) => {
  await openApp(page);
  await elevation(page, "X-Z");

  // Default snap step 0.1 mm: a free click lands near the target, on a 0.1 mm grid, in the view plane.
  await page.getByRole("button", { name: "• Joint" }).click();
  await clickAt(page, [2.26, 0, 1.13]);
  let n = (await page.evaluate(() => window.__osab!.state().model.nodes)).at(-1)!;
  expect(n.y).toBe(0);
  for (const [v, target] of [
    [n.x, 2.26],
    [n.z, 1.13],
  ]) {
    expect(Math.abs(v - target)).toBeLessThan(0.05);
    expect(Math.abs(v * 1e4 - Math.round(v * 1e4))).toBeLessThan(1e-6);
  }

  // Options > Preferences: a 500 mm step.
  await menu(page, "Options", "Preferences");
  await fill(page, "Drawing snap step", "500");
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  await clickAt(page, [3.7, 0, 2.8]);
  n = (await page.evaluate(() => window.__osab!.state().model.nodes)).at(-1)!;
  expect([n.x, n.y, n.z]).toEqual([3.5, 0, 3]);

  // Members too: from a free point to a grid point.
  await page.getByRole("button", { name: "╱ Frame" }).click();
  await clickAt(page, [1.1, 0, 2.1]);
  await clickAt(page, [6, 0, 4]);
  await page.keyboard.press("Escape");
  const m = await page.evaluate(() => window.__osab!.state().model);
  const e = m.frames.at(-1)!;
  const ends = e.nodes.map((id) => m.nodes.find((x) => x.id === id)!).map((x) => [x.x, x.y, x.z]);
  expect(ends).toEqual([
    [1, 0, 2],
    [6, 0, 4],
  ]);
  expect(e.label).toBe("D1");
});

test("model explorer: select by type, hide and show, open and assign definitions", async ({ page }) => {
  await openApp(page);
  await page.waitForFunction(() => window.__osab !== undefined);
  // B05 with its two levels as stories (the benchmark file has none).
  const withStories = { ...bench("model.json"), gui: { grid: { x: [], y: [], stories: [{ label: "Base", z: 0 }, { label: "Story1", z: 4 }] } } };
  await page.evaluate((m) => window.__osab!.open(m, "b05.json"), withStories);
  const tree = page.getByRole("tree", { name: "Model explorer" });
  const row = (name: string) => tree.getByRole("treeitem", { name, exact: true });
  await expandTree(page);
  const state = () => page.evaluate(() => window.__osab!.state());

  // Double-click a group selects its objects (B05's columns are members 1 and 3).
  await row("Columns").dblclick();
  expect((await state()).selection.frames.sort()).toEqual(["1", "3"]);

  // Right-click > Hide, then the toolbar's Show All.
  await row("Columns").click({ button: "right" });
  await page.getByRole("menuitem", { name: "Hide", exact: true }).click();
  expect((await state()).hidden.frames.sort()).toEqual(["1", "3"]);
  expect((await state()).selection.frames).toEqual([]);
  await expect(page.locator(".statusbar")).toContainText("2 hidden");
  await page.locator(".toolbar").getByRole("button", { name: "Show All" }).click();
  expect((await state()).hidden.frames).toEqual([]);

  // Object types only, with their counts and tree lines; the eye button hides a type.
  await expect(row("Columns")).toContainText("Columns (2)");
  await expect(row("Frames")).toContainText("Frames (3)");
  await expect(row("Columns").locator(".tree-guide")).toHaveCount(3); // Objects > Frames > Columns: one column per level
  await expect(tree.getByRole("treeitem", { name: "1", exact: true })).toHaveCount(0);
  await tree.getByRole("button", { name: "Hide Beams", exact: true }).click();
  expect((await state()).hidden.frames).toEqual(["2"]);
  await page.locator(".toolbar").getByRole("button", { name: "Show All" }).click();
  await row("Columns").dblclick();
  await page.locator(".toolbar").getByRole("button", { name: "Show Only" }).click();
  expect((await state()).hidden.frames).toEqual(["2"]);
  await page.locator(".toolbar").getByRole("button", { name: "Show All" }).click();

  // Right-click a section > Assign (to the selected members).
  await row("Columns").dblclick();
  await row("BEAM").click({ button: "right" });
  await page.getByRole("menuitem", { name: "Assign", exact: true }).click();
  const m = (await state()).model;
  expect(m.frames.map((e) => e.section)).toEqual(["BEAM", "BEAM", "BEAM"]);

  // Double-click a section opens Define > Frame Sections on it; Copy a material.
  await row("COL").dblclick();
  await expect(page.getByRole("dialog", { name: "Frame Sections" })).toContainText("Section COL");
  await page.getByRole("dialog").getByRole("button", { name: "Close", exact: true }).click();
  await row("steel").click({ button: "right" });
  await page.getByRole("menuitem", { name: "Copy", exact: true }).click();
  await expect(row("steel-copy")).toBeVisible();

  // Stories, top down; no load cases, combinations, grid or analysis rows.
  await expect(row("Stories")).toContainText("Stories (2)");
  const labels = await tree.getByRole("treeitem").evaluateAll((els) => els.map((e) => e.getAttribute("aria-label")));
  expect(labels.slice(labels.indexOf("Stories"))).toEqual(["Stories", "Story1", "Base"]);
  for (const gone of ["Load Cases", "Load Combinations", "Grid", "Analysis"]) await expect(row(gone)).toHaveCount(0);
  await row("Story1").dblclick();
  await expect(page.getByRole("dialog", { name: "Stories and Grid" })).toBeVisible();
});
