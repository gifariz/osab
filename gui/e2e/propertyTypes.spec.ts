// Area section property types by clicking: B56 is opened from a file without them (its WALL section gets Wall,
// PLANK Slab), PLANK is made a Wall section in Define > Area Sections (the type list follows: only "Wall"),
// its modifiers are set in their own window, Assign > Area Section lists the sections by property type,
// Check Model notes the floors with a wall section, and every reference value is still matched (the property type
// changes no result; m11 does nothing on a Membrane section).

import { expect, test } from "@playwright/test";

import { bench, menu, openApp, comparePublic } from "./helpers";

test("property types: B56's sections get Slab and Wall, a change of type and modifiers in their window keep its reference results", async ({ page }) => {
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "b56.json"), bench("b56_one_way_floors", "model.json"));
  let m = await page.evaluate(() => window.__osab!.state().model);
  expect(Object.fromEntries(m.area_sections.map((s) => [s.id, s.property_type]))).toEqual({ PLANK: "slab", WALL: "wall" });

  await menu(page, "Define", "Area Sections");
  const dlg = page.getByRole("dialog", { name: "Area Sections" });
  await dlg.getByLabel("Area Sections", { exact: true }).selectOption("WALL");
  await expect(dlg.getByLabel("Property type")).toHaveValue("wall");
  await expect(dlg.getByLabel("Wall type")).toBeDisabled();
  await dlg.getByLabel("Area Sections", { exact: true }).selectOption("PLANK");
  await expect(dlg.getByLabel("Property type")).toHaveValue("slab");
  await expect(dlg.getByLabel("Slab type")).toBeEnabled();
  await dlg.getByLabel("Property type").selectOption("wall");
  await expect(dlg.getByLabel("Wall type")).toBeDisabled();
  await expect(dlg.getByLabel("Wall type")).toHaveValue("wall");

  // The modifiers window: Esc closes it alone, Cancel keeps the old values, OK hands them to the form.
  const open = () => dlg.getByRole("button", { name: "Property Modifiers…" }).click();
  const win = page.getByRole("dialog", { name: "Property Modifiers" });
  await expect(dlg.locator(".section-modifiers")).not.toContainText("m11");
  await open();
  await win.getByLabel("m11", { exact: true }).fill("0.7");
  await page.keyboard.press("Escape");
  await expect(win).toHaveCount(0);
  await expect(dlg).toBeVisible();
  await open();
  await expect(win.getByLabel("m11", { exact: true })).toHaveValue("1");
  await win.getByLabel("m11", { exact: true }).fill("0.5");
  await win.getByRole("button", { name: "Cancel", exact: true }).click();
  await expect(dlg.locator(".section-modifiers")).not.toContainText("m11");
  await open();
  await win.getByLabel("m11", { exact: true }).fill("0.5");
  if (process.env.OSAB_SHOTS) await page.screenshot({ path: `${process.env.OSAB_SHOTS}/property-modifiers.png` });
  await win.getByRole("button", { name: "OK", exact: true }).click();
  await expect(dlg).toContainText("m11 0.5");
  if (process.env.OSAB_SHOTS) await page.screenshot({ path: `${process.env.OSAB_SHOTS}/property-type.png` });
  await dlg.getByRole("button", { name: "Apply", exact: true }).click();
  await dlg.getByRole("button", { name: "Close", exact: true }).click();
  m = await page.evaluate(() => window.__osab!.state().model);
  const plank = m.area_sections.find((s) => s.id === "PLANK")!;
  expect(plank.property_type).toBe("wall");
  expect(plank.modifiers).toEqual({ m11: 0.5 });
  expect(plank.one_way).toBe(true);

  // Assign > Area Section: the lists are grouped by property type.
  const floor = m.areas.find((a) => a.section === "PLANK")!.id;
  await page.evaluate((id) => window.__osab!.state().select([{ kind: "area", id }], "replace"), floor);
  await menu(page, "Assign", "Area Section");
  const groups = await page.getByRole("dialog").getByLabel("Area section", { exact: true }).evaluate((s) => [...s.querySelectorAll("optgroup")].map((g) => `${g.label}: ${[...g.querySelectorAll("option")].map((o) => o.textContent).join(",")}`));
  expect(groups).toEqual(["Wall: PLANK,WALL"]);
  await page.getByRole("dialog").getByRole("button", { name: "Cancel", exact: true }).click();

  await menu(page, "Analyze", "Check Model");
  await expect(page.getByRole("dialog", { name: "Check Model" })).toContainText("Floors with a wall section");
  // The memory the analysis needs, from the mesh step and the solver's plan.
  await expect(page.getByTestId("memory-estimate")).toContainText(/Memory needed: about [0-9.]+ GB at most.* [0-9]+ equations/);
  await page.keyboard.press("Escape");

  await page.keyboard.press("F5");
  await expect(page.getByText("Analysis complete. Equilibrium check passed.")).toBeVisible();
  expect(await comparePublic(page, "b56_one_way_floors")).toBeGreaterThan(0);
});
