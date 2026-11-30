// Section shapes by clicking (docs/phases/SECTION_SHAPES_PLAN.md): B65 opened with five of its sections as
// plain numbers, then made again in Define > Frame Sections from their shapes (a channel, a mirrored angle
// with a product of inertia, a tapered concrete L, a filled tube and an encased circle); every reference value
// still matches. The dialog draws each shape and shows its numbers; the Frame Sections table lists them.

import { expect, test, type Page } from "@playwright/test";

import { bench as benchFile, chooseTables, fill, menu, openApp, comparePublic } from "./helpers";

const shots = process.env.OSAB_SHOTS;

/** Selects section `id` in the dialog, gives it a shape and dimensions (mm), and applies. */
async function reshape(page: Page, id: string, kind: string, mm: Record<string, string>, extra?: (page: Page) => Promise<void>) {
  const dlg = page.getByRole("dialog");
  await dlg.getByLabel("Sections").selectOption(id);
  await dlg.getByLabel("Section shape").selectOption(kind);
  for (const [label, v] of Object.entries(mm)) await fill(page, label, v);
  if (extra) await extra(page);
  await expect(dlg.getByTestId("shape-props")).toBeVisible();
  await expect(dlg.getByRole("img", { name: "Section drawing" })).toBeVisible();
  await dlg.getByRole("button", { name: "Apply" }).click();
  await expect(dlg.getByText(`Section ${id}`)).toBeVisible();
}

test("B65: sections made from their shapes by clicking match the reference values", async ({ page }) => {
  const bench = (f: string) => benchFile("b65_section_shapes", f);
  await openApp(page);
  const model = bench("model.json");
  // Five sections become plain numbers (a rectangle's), to be made again from their shapes.
  const redo = ["CH", "AN", "CL", "FT", "EC"];
  for (const s of model.sections) {
    if (!redo.includes(s.id)) continue;
    delete s.shape;
    Object.assign(s, { A: 0.01, I22: 1e-5, I33: 1e-5, J: 1e-5 });
  }
  await page.evaluate((m) => window.__osab!.open(m, "b65.json"), model);
  await menu(page, "Define", "Frame Sections");

  await reshape(page, "CH", "channel", { "Total depth": "300", "Flange width": "100", "Flange thickness": "12", "Web thickness": "8" });
  await reshape(page, "AN", "angle", { "Vertical leg": "150", "Horizontal leg": "100", "Horizontal leg thickness": "12", "Vertical leg thickness": "10" }, async (p) => {
    await p.getByRole("dialog").getByLabel("Mirror about local 2").check();
  });
  // The angle has a product of inertia and its centroid away from the middle.
  await expect(page.getByTestId("shape-props")).toContainText("I23");
  if (shots) await page.screenshot({ path: `${shots}/section-angle.png` });
  await reshape(page, "CL", "concrete_l", {
    "Vertical leg": "600",
    "Horizontal leg": "500",
    "Horizontal leg thickness": "150",
    "Vertical leg thickness at the corner": "300",
    "Web thickness at the tip": "250",
  });
  await reshape(page, "FT", "filled_tube", { "Total depth": "300", "Total width": "200", "Flange thickness": "12", "Web thickness": "10" }, async (p) => {
    await p.getByRole("dialog").getByLabel("Steel material").selectOption("S");
    await p.getByRole("dialog").getByLabel("Fill material").selectOption("C");
  });
  await reshape(page, "EC", "encased_circle", { "Outside diameter": "800", "Steel depth": "400", "Steel flange width": "200", "Steel flange thickness": "16", "Steel web thickness": "10" }, async (p) => {
    await p.getByRole("dialog").getByLabel("Steel material").selectOption("S");
    await p.getByRole("dialog").getByLabel("Encasement material").selectOption("C");
  });
  if (shots) await page.screenshot({ path: `${shots}/section-encased.png` });
  await page.getByRole("dialog").getByRole("button", { name: "Close", exact: true }).click();

  // The shapes as the file has them (lengths, mirror, materials).
  const sections = await page.evaluate(() => window.__osab!.state().model.sections);
  for (const id of redo) {
    const ours = sections.find((s) => s.id === id)!;
    const want = bench("model.json").sections.find((s: { id: string }) => s.id === id).shape;
    expect(ours.shape, id).toEqual(want);
  }
  expect(sections.find((s) => s.id === "AN")!.I23).toBeLessThan(0);

  await page.keyboard.press("F5");
  await expect(page.getByRole("status")).toContainText("Analysis complete");
  expect(await comparePublic(page, "b65_section_shapes")).toBeGreaterThan(0);

  // The Frame Sections table: every section with its shape.
  await menu(page, "Display", "Tables");
  await chooseTables(page, ["Frame Sections"]);
  await expect(page.getByTestId("table-frameSections").locator("tbody tr")).toHaveCount(model.sections.length);
  await expect(page.getByTestId("table-frameSections")).toContainText("Concrete-Encased I (Circle)");
});

test("B66: steel list sections picked in the dialog match the reference values", async ({ page }) => {
  const bench = (f: string) => benchFile("b66_steel_list", f);
  await openApp(page);
  const model = bench("model.json");
  // A wide flange and an unequal angle (with I23 from its fillet) become plain numbers, then are picked again.
  const redo: [string, string][] = [
    ["W14X90", "W"],
    ["L6X4X1/2", "L"],
  ];
  for (const s of model.sections) {
    if (!redo.some(([n]) => n === s.id)) continue;
    delete s.shape;
    Object.assign(s, { A: 0.01, I22: 1e-5, I33: 1e-5, J: 1e-5 });
  }
  await page.evaluate((m) => window.__osab!.open(m, "b66.json"), model);
  await menu(page, "Define", "Frame Sections");
  const dlg = page.getByRole("dialog");
  for (const [name, type] of redo) {
    await dlg.getByLabel("Sections").selectOption(name);
    await dlg.getByLabel("Section shape").selectOption("aisc");
    await dlg.getByLabel("Shape type").selectOption(type);
    await dlg.getByLabel("Section in the list").selectOption(name);
    await expect(dlg.getByTestId("shape-props")).toBeVisible();
    if (shots && type === "L") await page.screenshot({ path: `${shots}/section-list.png` });
    await dlg.getByRole("button", { name: "Apply" }).click();
    await expect(dlg.getByText(`Section ${name}`)).toBeVisible();
  }
  // The search finds a name in any type.
  await dlg.getByLabel("Section shape").selectOption("aisc");
  await fill(page, "Search", "HSS20.000");
  const found = await dlg.getByLabel("Section in the list").locator("option").allTextContents();
  expect(found.length).toBeGreaterThan(1);
  expect(found.every((n) => n.startsWith("HSS20.000"))).toBe(true);
  await dlg.getByRole("button", { name: "Close", exact: true }).click();

  const sections = await page.evaluate(() => window.__osab!.state().model.sections);
  for (const [name] of redo) expect(sections.find((s) => s.id === name)!.shape).toMatchObject({ type: "aisc", name });
  expect(sections.find((s) => s.id === "L6X4X1/2")!.I23).toBeGreaterThan(0);
  await page.keyboard.press("F5");
  await expect(page.getByRole("status")).toContainText("Analysis complete");
  expect(await comparePublic(page, "b66_steel_list")).toBeGreaterThan(0);
});
