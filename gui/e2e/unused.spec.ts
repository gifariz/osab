// Define > Materials (and the section windows): Delete Unused lists the items nothing uses, all ticked, and deletes
// the ticked ones in one step.

import { expect, test } from "@playwright/test";

import { menu, openApp } from "./helpers";

test("Delete Unused: the unused materials, ticked; delete the ticked ones, undo brings them back", async ({ page }) => {
  await openApp(page);
  // A new model's materials are used by its area sections (Slab1 concrete, Deck1 steel); two more are not.
  await page.evaluate(() => {
    const m = structuredClone(window.__osab!.state().model);
    m.materials.push({ ...m.materials[0], id: "SPARE1" }, { ...m.materials[0], id: "SPARE2" });
    window.__osab!.open(m, "unused.json");
  });
  const ids = () => page.evaluate(() => window.__osab!.state().model.materials.map((x) => x.id));
  const before = await ids();
  await menu(page, "Define", "Materials");
  const dlg = page.getByRole("dialog");
  await dlg.getByRole("button", { name: "Delete Unused…" }).click();
  const list = dlg.getByRole("group", { name: "Unused items" });
  await expect(list.getByRole("checkbox")).toHaveCount(2);
  // Keep SPARE2: untick it.
  await list.getByLabel("SPARE2").uncheck();
  await list.getByRole("button", { name: "Delete (1)" }).click();
  expect(await ids()).toEqual(before.filter((x) => x !== "SPARE1"));
  await dlg.getByRole("button", { name: "Close", exact: true }).click();
  await page.keyboard.press("Control+z");
  expect(await ids()).toEqual(before);
});
