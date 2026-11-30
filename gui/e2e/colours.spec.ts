// A new view's look: colours by object type (columns, beams, floors grey, walls red), joints without their dots
// (still clicked), and Show Only keeping the joints of the objects it shows.

import { expect, test, type Page } from "@playwright/test";

import { clickAt, menu, openApp } from "./helpers";

/** A floor F1 at z = 4 on a wall W1 along y = 0, a column C1 at (0, 6) and a beam B1 from (0, 6) to (6, 6). */
async function openSmall(page: Page) {
  await openApp(page);
  await page.evaluate(() => {
    const m = structuredClone(window.__osab!.state().model);
    m.nodes = [];
    const node = (x: number, y: number, z: number) => {
      const id = String(m.nodes.length + 1);
      m.nodes.push({ id, x, y, z });
      return id;
    };
    const [a, b, c, d] = [node(0, 0, 4), node(6, 0, 4), node(6, 6, 4), node(0, 6, 4)];
    m.areas = [
      { id: "F1", nodes: [a, b, c, d], section: "Slab1" },
      { id: "W1", nodes: [node(0, 0, 0), node(6, 0, 0), b, a], section: "Wall1" },
    ];
    m.frames = [
      { id: "C1", type: "frame", nodes: [node(0, 6, 0), d], material: "Concrete", section: "FSEC1" },
      { id: "B1", type: "frame", nodes: [d, c], material: "Concrete", section: "FSEC1" },
    ];
    m.supports = [];
    delete m.gui!.viewOptions;
    window.__osab!.open(m, "small.json");
  });
}

test("a new view colours by object type and leaves out the joint dots; joints can still be clicked", async ({ page }) => {
  await openSmall(page);
  const o = await page.evaluate(() => window.__osab!.state().display.options);
  expect([o.colorBy, o.jointsInvisible]).toEqual(["types", true]);
  await menu(page, "View", "Set Display Options");
  const dialog = page.getByRole("dialog", { name: "Set Display Options" });
  await expect(dialog.getByLabel("Colors by")).toHaveValue("types");
  await expect(dialog.getByLabel("Invisible")).toBeChecked();
  await dialog.getByRole("button", { name: "Cancel" }).click();
  // An invisible joint is still picked.
  await clickAt(page, [6, 6, 4]);
  expect((await page.evaluate(() => window.__osab!.state().selection)).nodes).toEqual(["3"]);
});

test("Show Only shows the joints of the objects shown, and no others", async ({ page }) => {
  await openSmall(page);
  await clickAt(page, [3, 6, 4]);
  expect((await page.evaluate(() => window.__osab!.state().selection)).frames).toEqual(["B1"]);
  await page.locator(".toolbar").getByRole("button", { name: "Show Only" }).click();
  const hidden = await page.evaluate(() => window.__osab!.state().hidden);
  const all = await page.evaluate(() => window.__osab!.state().model.nodes.map((n) => n.id));
  // B1 runs from joint 4 to joint 3.
  expect(all.filter((id) => !hidden.nodes.includes(id)).sort()).toEqual(["3", "4"]);
  expect([hidden.frames, hidden.areas.sort()]).toEqual([["C1"], ["F1", "W1"]]);
  // Its end joints can be clicked; the others cannot.
  await clickAt(page, [6, 6, 4]);
  expect((await page.evaluate(() => window.__osab!.state().selection)).nodes).toEqual(["3"]);
  await page.keyboard.press("Escape");
  await clickAt(page, [6, 0, 4]);
  expect((await page.evaluate(() => window.__osab!.state().selection)).nodes).toEqual([]);
});
