// Assigning a section from the Model Explorer: drag its row onto a member in the view (nothing selected), or onto
// the view with members selected, or its right-click Assign.

import { expect, test, type Page } from "@playwright/test";

import { expandTree, openApp, screen, elevation } from "./helpers";

/** Columns M1 (x = 0) and M2 (x = 6) from z = 0 to 3, beam M3 from (0, 0, 3) to (6, 0, 3); sections FSEC1 and COL2. */
async function openPortal(page: Page) {
  await openApp(page);
  await page.evaluate(() => {
    const m = structuredClone(window.__osab!.state().model);
    m.sections.push({ ...m.sections[0], id: "COL2" });
    m.nodes = [
      { id: "1", x: 0, y: 0, z: 0 },
      { id: "2", x: 0, y: 0, z: 3 },
      { id: "3", x: 6, y: 0, z: 0 },
      { id: "4", x: 6, y: 0, z: 3 },
    ];
    const frame = (id: string, a: string, b: string) => ({ id, type: "frame" as const, nodes: [a, b] as [string, string], material: "Steel", section: "FSEC1" });
    m.frames = [frame("M1", "1", "2"), frame("M2", "3", "4"), frame("M3", "2", "4")];
    m.areas = [];
    window.__osab!.open(m, "portal.json");
  });
  await elevation(page, "X-Z");
  await expandTree(page);
}

const sections = (page: Page) => page.evaluate(() => Object.fromEntries(window.__osab!.state().model.frames.map((e) => [e.id, e.section])));
const row = (page: Page, name: string) => page.getByRole("tree", { name: "Model explorer" }).getByRole("treeitem", { name, exact: true });

/** Drags a tree row onto a model point in the view. */
async function dropOn(page: Page, name: string, p: [number, number, number]) {
  const at = await screen(page, p);
  const box = (await page.locator("[data-testid=viewport]").boundingBox())!;
  await row(page, name).dragTo(page.locator("[data-testid=viewport]"), { targetPosition: { x: at.x - box.x, y: at.y - box.y } });
}

test("drag a section onto a member assigns it; with members selected, to the selection", async ({ page }) => {
  await openPortal(page);
  // Nothing selected: the member under the drop point gets it.
  await dropOn(page, "COL2", [3, 0, 3]);
  expect(await sections(page)).toEqual({ M1: "FSEC1", M2: "FSEC1", M3: "COL2" });
  await expect(page.getByText("COL2 assigned to 1 object(s).")).toBeVisible();
  // Columns selected: the drop goes to them, wherever it lands.
  await page.evaluate(() => window.__osab!.state().select([{ kind: "frame", id: "M1" }, { kind: "frame", id: "M2" }], "add"));
  await dropOn(page, "COL2", [3, 0, 1.5]);
  expect(await sections(page)).toEqual({ M1: "COL2", M2: "COL2", M3: "COL2" });
});

test("right-click Assign is the only assign item, and needs a selection", async ({ page }) => {
  await openPortal(page);
  await row(page, "FSEC1").click({ button: "right" });
  const assign = page.getByRole("menuitem", { name: "Assign", exact: true });
  await expect(assign).toBeDisabled();
  await page.keyboard.press("Escape");
  await page.evaluate(() => window.__osab!.state().select([{ kind: "frame", id: "M3" }], "add"));
  await row(page, "COL2").click({ button: "right" });
  await page.getByRole("menuitem", { name: "Assign", exact: true }).click();
  expect((await sections(page)).M3).toBe("COL2");
});
