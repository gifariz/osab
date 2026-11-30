// Deck sections by clicking: B73 is opened with its two floors on plain slab sections, both are made decks in
// Define > Area Sections (DF a filled deck typed field by field, DS a solid slab), the shell type is fixed at
// Membrane and one-way load distribution is always on, the dialog shows the weight per area, Assign > Area
// Section lists them under Deck, and F5 matches B73's reference reactions and beam end forces.

import { expect, test } from "@playwright/test";

import { bench, menu, openApp, comparePublic } from "./helpers";

test("deck sections: B73's floors made decks by clicking match its reference results", async ({ page }) => {
  await openApp(page);
  const file = bench("b73_deck_floors", "model.json");
  // The floors start on plain Shell-Thin slab sections of the same names.
  file.area_sections = file.area_sections.map((s: { id: string }) => ({ id: s.id, type: "shell-thin", material: "4000Psi", thickness: 0.2 }));
  await page.evaluate((m) => window.__osab!.open(m, "b73.json"), file);

  await menu(page, "Define", "Area Sections");
  const dlg = page.getByRole("dialog", { name: "Area Sections" });
  await dlg.getByLabel("Area Sections", { exact: true }).selectOption("DF");
  await dlg.getByLabel("Property type").selectOption("deck");
  await expect(dlg.getByLabel("Shell type")).toBeDisabled();
  await expect(dlg.getByLabel("Shell type")).toHaveValue("membrane");
  await expect(dlg.getByLabel("Use special one-way load distribution")).toBeChecked();
  await expect(dlg.getByLabel("Use special one-way load distribution")).toBeDisabled();
  await expect(dlg.getByLabel("Deck type")).toHaveValue("filled");
  await dlg.getByLabel("Slab material").selectOption("4000Psi");
  await dlg.getByLabel("Deck material").selectOption("A992Fy50");
  for (const [label, value] of [
    ["Slab depth", "65"],
    ["Rib depth", "75"],
    ["Rib width at top", "150"],
    ["Rib width at bottom", "120"],
    ["Rib spacing", "300"],
    ["Deck shear thickness", "1"],
    ["Deck unit weight", "0.1"],
  ]) await dlg.getByLabel(label, { exact: true }).fill(value);
  // 0.09875 m of concrete x 23.563 kN/m3 + 0.1 kN/m2.
  await expect(dlg).toContainText("Weight per area: 2.427 kN/m²");
  if (process.env.OSAB_SHOTS) await page.screenshot({ path: `${process.env.OSAB_SHOTS}/deck-section.png` });
  await dlg.getByRole("button", { name: "Apply", exact: true }).click();

  await dlg.getByLabel("Area Sections", { exact: true }).selectOption("DS");
  await dlg.getByLabel("Property type").selectOption("deck");
  await dlg.getByLabel("Deck type").selectOption("solid");
  await expect(dlg.getByLabel("Rib depth", { exact: true })).toHaveCount(0);
  await dlg.getByLabel("Slab depth", { exact: true }).fill("150");
  await dlg.getByLabel("Deck material").selectOption("A992Fy50");
  await dlg.getByRole("button", { name: "Apply", exact: true }).click();
  await dlg.getByRole("button", { name: "Close", exact: true }).click();

  const m = await page.evaluate(() => window.__osab!.state().model);
  expect(m.area_sections).toEqual(bench("b73_deck_floors", "model.json").area_sections);

  await page.evaluate(() => window.__osab!.state().select([{ kind: "area", id: "DF" }], "replace"));
  await menu(page, "Assign", "Area Section");
  const groups = await page.getByRole("dialog").getByLabel("Area section", { exact: true }).evaluate((s) => [...s.querySelectorAll("optgroup")].map((g) => `${g.label}: ${[...g.querySelectorAll("option")].map((o) => o.textContent).join(",")}`));
  expect(groups).toEqual(["Deck: DF,DS"]);
  await page.getByRole("dialog").getByRole("button", { name: "Cancel", exact: true }).click();

  await page.keyboard.press("F5");
  await expect(page.getByText("Analysis complete. Equilibrium check passed.")).toBeVisible();
  // The beams' end forces and the reactions (the app's results have their own stations; `osab bench` checks all 352).
  expect(await comparePublic(page, "b73_deck_floors", {}, (v) => v.kind !== "force" || v.at === "i" || v.at === "j")).toBeGreaterThan(0);
});
