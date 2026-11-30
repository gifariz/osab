// Draw > Snap Options (what drawing snaps to; snaps only) and gluing joints to grid lines in Stories and Grid
// (ROADMAP 19f's reference menu: snap options; glue joints to grids).

import { expect, test } from "@playwright/test";

import { clickAt, fill, menu, newModelSteps, openApp } from "./helpers";

test("snap options: members' midpoints, and snaps only; joints move with their grid line", async ({ page }) => {
  await openApp(page);
  await menu(page, "File", "New Model");
  await newModelSteps(page);
  await fill(page, "X grid spacings", "6, 6");
  await fill(page, "Y grid spacings", "5");
  await fill(page, "Story heights", "4");
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  await page.getByRole("button", { name: "Plan", exact: true }).click();
  const model = () => page.evaluate(() => window.__osab!.state().model);

  // A diagonal member A1-B2; its midpoint (3, 2.5) is no grid crossing.
  await page.getByRole("button", { name: "╱ Frame" }).click();
  await clickAt(page, [0, 0, 4]);
  await clickAt(page, [6, 5, 4]);
  await page.keyboard.press("Escape");

  // Snap to midpoints only, and draw with snaps only: a joint at the midpoint lands exactly there.
  await menu(page, "Draw", "Snap Options");
  const dlg = page.getByRole("dialog", { name: "Snap Options" });
  await dlg.getByLabel("Grid crossings").uncheck();
  await dlg.getByLabel("Members' midpoints").check();
  await dlg.getByLabel("Draw using snaps only (no points between them)").check();
  await dlg.getByRole("button", { name: "Close", exact: true }).click();
  expect(await page.evaluate(() => window.__osab!.prefs().snaps)).toEqual({ grid: false, joints: true, midpoints: true, only: true });
  await page.getByRole("button", { name: "• Joint", exact: true }).click();
  await clickAt(page, [3, 2.5, 4]);
  let nodes = (await model()).nodes;
  expect(nodes.some((n) => Math.abs(n.x - 3) < 1e-9 && Math.abs(n.y - 2.5) < 1e-9 && n.z === 4)).toBe(true);
  const count = nodes.length;
  // Snaps only, nothing to snap to there: no joint.
  await clickAt(page, [10, 1, 4]);
  expect((await model()).nodes).toHaveLength(count);
  await page.keyboard.press("Escape");

  // Glue: line B moves to 7 and the joint at B2 with it (the member's end follows).
  await menu(page, "Edit", "Edit Grid");
  const grid = page.getByRole("dialog", { name: "Stories and Grid" });
  await grid.getByLabel("Move joints with their grid lines").check();
  await grid.getByLabel("X line 2 value").fill("7");
  await grid.getByRole("button", { name: "OK" }).click();
  nodes = (await model()).nodes;
  expect(nodes.some((n) => n.x === 7 && n.y === 5 && n.z === 4)).toBe(true);
  expect(nodes.some((n) => n.x === 6)).toBe(false);
  expect((await model()).gui!.grid!.x.map((l) => l.coord)).toEqual([0, 7, 12]);
});
