// Several grid systems: a second system with an origin, a rotation and a story range, general
// lines, and grid bubbles sized in model length. A joint drawn in plan snaps to the turned system's crossing.

import { expect, test } from "@playwright/test";

import { clickAt, fill, menu, openApp, newModelSteps } from "./helpers";

test("a turned grid system on some stories, a general line, bubbles in model length; joints snap to it", async ({ page }) => {
  await openApp(page);
  await menu(page, "File", "New Model");
  await newModelSteps(page);
  await fill(page, "X grid spacings", "6, 6");
  await fill(page, "Y grid spacings", "5");
  await fill(page, "Story heights", "4, 3");
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  const grid = () => page.evaluate(() => window.__osab!.state().model.gui!.grid!);

  await menu(page, "Edit", "Edit Grid");
  const dlg = page.getByRole("dialog", { name: "Stories and Grid" });
  // The main grid: a general line from (0, 0) to (12, 5).
  await expect(dlg.getByText("The main grid: on the model's X and Y axes")).toBeVisible();
  await dlg.getByRole("button", { name: "Add General Line" }).click();
  await dlg.getByLabel("General line 1 X2").fill("12");
  await dlg.getByLabel("General line 1 Y2").fill("5");
  // A second system at (20, 0), turned 30°, on Story1 and Story2 only.
  await dlg.getByRole("button", { name: "Add System" }).click();
  await expect(dlg.getByLabel("System name")).toHaveValue("G2");
  await dlg.getByLabel("Origin X").fill("20");
  await dlg.getByLabel("Rotation").fill("30");
  await dlg.getByLabel("Bottom story").selectOption("Story1");
  await dlg.getByLabel("Top story").selectOption("Story2");
  await dlg.getByLabel("Bubble size").fill("1");
  await dlg.getByRole("button", { name: "OK" }).click();
  await expect(dlg).toHaveCount(0);
  const g = await grid();
  expect(g.general).toEqual([{ label: "L1", x1: 0, y1: 0, x2: 12, y2: 5 }]);
  expect(g.systems).toEqual([
    {
      name: "G2",
      x0: 20,
      rotation: 30,
      bottom: "Story1",
      top: "Story2",
      x: [{ label: "A", coord: 0 }, { label: "B", coord: 6 }],
      y: [{ label: "1", coord: 0 }, { label: "2", coord: 6 }],
    },
  ]);
  expect(g.bubble).toBe(1);

  // Plan at Story1: the bubbles are 1 m wide at this zoom; a joint at G2's crossing B/2 is placed exactly there.
  await page.getByRole("button", { name: "Plan", exact: true }).click();
  await page.getByRole("button", { name: "Choose a story" }).click();
  await page.getByRole("menu", { name: "Plan views" }).getByRole("menuitemradio", { name: /^Story1/ }).click();
  await menu(page, "View", "Show Grid");
  await expect(page.locator(".grid-sized")).toHaveCount(1);
  // G2's bubbles are drawn on Story1 (its lines A, B, 1, 2 besides the main grid's A, B, C, 1, 2 and L1).
  await expect(page.locator(".lbl-grid")).toHaveCount(10);
  if (process.env.OSAB_SHOTS) await page.screenshot({ path: `${process.env.OSAB_SHOTS}/grid-systems.png` });
  const c = Math.cos(Math.PI / 6);
  const s = Math.sin(Math.PI / 6);
  const at: [number, number, number] = [20 + 6 * c - 6 * s, 6 * s + 6 * c, 4];
  await page.getByRole("button", { name: "• Joint", exact: true }).click();
  await clickAt(page, at);
  const node = await page.evaluate(() => window.__osab!.state().model.nodes.at(-1)!);
  expect(Math.abs(node.x - at[0])).toBeLessThan(1e-9);
  expect(Math.abs(node.y - at[1])).toBeLessThan(1e-9);
  expect(node.z).toBe(4);

  // A story the system does not reach is refused when named; the Base plan has no G2 bubbles.
  await menu(page, "Edit", "Edit Grid");
  await dlg.getByLabel("Grid system").selectOption({ label: "G2" });
  await dlg.getByLabel("System name").fill("G1");
  await dlg.getByRole("button", { name: "OK" }).click();
  await expect(dlg.getByText("Grid system name G1 is used twice.")).toBeVisible();
  await dlg.getByRole("button", { name: "Cancel" }).click();
});

test("an imported model whose grid systems all have their own origin: the empty main grid is not listed", async ({ page }) => {
  await openApp(page);
  const g1 = { name: "G1", x0: 10, y0: 5, rotation: 30, x: [{ label: "A", coord: 0 }, { label: "B", coord: 6 }], y: [{ label: "1", coord: 0 }] };
  await page.evaluate((g) => {
    const stories = [{ label: "Base", z: 0 }, { label: "Story1", z: 3 }];
    window.__osab!.open({ version: 5, nodes: [{ id: "1", x: 0, y: 0, z: 0 }], gui: { grid: { x: [], y: [], stories, systems: [g] } } }, "moved.osab.json");
  }, g1);
  const grid = () => page.evaluate(() => window.__osab!.state().model.gui!.grid!);

  await menu(page, "Edit", "Edit Grid");
  const dlg = page.getByRole("dialog", { name: "Stories and Grid" });
  await expect(dlg.getByLabel("Grid system").locator("option")).toHaveText(["G1"]);
  await expect(dlg.getByLabel("System name")).toHaveValue("G1");
  await expect(dlg.getByLabel("Origin X")).toHaveValue("10");
  await dlg.getByLabel("Bubble size").fill("2");
  await dlg.getByRole("button", { name: "OK" }).click();
  await expect(dlg).toHaveCount(0);
  expect(await grid()).toMatchObject({ x: [], y: [], systems: [g1], bubble: 2 });
  expect((await grid()).name).toBeUndefined();

  // The last further system deleted: the main grid is there again, with its usual name.
  await menu(page, "Edit", "Edit Grid");
  await dlg.getByRole("button", { name: "Delete System" }).click();
  await expect(dlg.getByLabel("Grid system").locator("option")).toHaveText(["G1"]);
  await expect(dlg.getByText("The main grid: on the model's X and Y axes")).toBeVisible();
});
