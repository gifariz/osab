// Plan views of a file without a grid: they step through the file's stories with the story's name in the
// status bar, and show the column and walls of the story below as outlines that can be clicked.

import { expect, test, type Page } from "@playwright/test";

import { clickAt, openApp } from "./helpers";

/**
 * Stories Base 0, L1 3, L2 6 and no grid. Story L1: a 1 m column C at (0, 0) and an L of walls (Wall1, 0.2 thick)
 * along y = 4 from x = 2 to 6 and along x = 6 from y = 4 to 8; a joint at z = 1.5 (not a story).
 */
async function openWalls(page: Page) {
  await openApp(page);
  await page.evaluate(() => {
    const m = structuredClone(window.__osab!.state().model);
    delete m.gui!.grid;
    m.stories = [
      { id: "Base", z: 0 },
      { id: "L1", z: 3 },
      { id: "L2", z: 6 },
    ];
    m.nodes = [];
    const node = (x: number, y: number, z: number) => {
      const id = String(m.nodes.length + 1);
      m.nodes.push({ id, x, y, z });
      return id;
    };
    // A 1 m square column, so its outline lies well away from its joint.
    m.sections.push({ ...m.sections[0], id: "COL", shape: { type: "rectangle", depth: 1, width: 1 } });
    m.frames = [{ id: "C", type: "frame", nodes: [node(0, 0, 0), node(0, 0, 3)], material: "Concrete", section: "COL" }];
    node(0, 0, 1.5);
    node(0, 0, 6);
    const wall = (id: string, [x0, y0]: [number, number], [x1, y1]: [number, number]) =>
      m.areas.push({ id, nodes: [node(x0, y0, 0), node(x1, y1, 0), node(x1, y1, 3), node(x0, y0, 3)], section: "Wall1" });
    m.areas = [];
    wall("W1", [2, 4], [6, 4]);
    wall("W2", [6, 4], [6, 8]);
    window.__osab!.open(m, "walls.json");
  });
}
const at = (page: Page) => page.evaluate(() => window.__osab!.state().view.at);

test("plans step through the file's stories only, with the story's name in the status bar", async ({ page }) => {
  await openWalls(page);
  await page.getByRole("button", { name: "Plan", exact: true }).click();
  expect(await at(page)).toBe(6);
  await expect(page.locator(".status-cell", { hasText: "Plan View - L2" })).toBeVisible();
  await page.keyboard.press("PageDown");
  expect(await at(page)).toBe(3);
  await expect(page.locator(".status-cell", { hasText: "Plan View - L1" })).toBeVisible();
  await page.keyboard.press("PageDown");
  expect(await at(page)).toBe(0);
  await page.keyboard.press("PageUp");
  expect(await at(page)).toBe(3);
});

test("a plan shows the story below: clicking a wall's band or a column's outline selects it", async ({ page }) => {
  await openWalls(page);
  await page.getByRole("button", { name: "Plan", exact: true }).click();
  await page.keyboard.press("PageDown");
  expect(await at(page)).toBe(3);
  const selection = () => page.evaluate(() => window.__osab!.state().selection);
  // The wall's outer face, half its thickness from its line.
  await clickAt(page, [4, 3.9, 3]);
  expect((await selection()).areas).toEqual(["W1"]);
  await page.keyboard.press("Escape");
  // The far face of the corner, where the two walls join.
  await clickAt(page, [6.1, 6, 3]);
  expect((await selection()).areas).toEqual(["W2"]);
  await page.keyboard.press("Escape");
  // The column's square at its top joint.
  await clickAt(page, [0.5, 0.2, 3]);
  expect((await selection()).frames).toEqual(["C"]);
  if (process.env.OSAB_SHOTS) await page.screenshot({ path: `${process.env.OSAB_SHOTS}/story-below.png` });
  // The base plan has no story below.
  await page.keyboard.press("Escape");
  await page.keyboard.press("PageDown");
  expect(await at(page)).toBe(0);
  await clickAt(page, [4, 3.9, 0]);
  expect((await selection()).areas).toEqual([]);
});
