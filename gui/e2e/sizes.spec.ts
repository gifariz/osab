// Right-clicking a story in the Model Explorer selects, deselects or shows only its objects; Options > Preferences
// sets the sizes of texts, joint dots, lines and symbols, saved on this computer.

import { expect, test, type Page } from "@playwright/test";

import { expandTree, menu, openApp } from "./helpers";

/** Stories Base 0, Story1 3, Story2 6: columns M1, M2 (x = 0) and M3, M4 (x = 6), beams M5 (z = 3) and M6 (z = 6). */
async function openFrame(page: Page) {
  await openApp(page);
  await page.evaluate(() => {
    const m = structuredClone(window.__osab!.state().model);
    m.gui!.grid!.stories = [
      { label: "Base", z: 0 },
      { label: "Story1", z: 3 },
      { label: "Story2", z: 6 },
    ];
    const id: Record<string, string> = {};
    m.nodes = [];
    for (const x of [0, 6])
      for (const z of [0, 3, 6]) {
        id[`${x},${z}`] = String(m.nodes.length + 1);
        m.nodes.push({ id: id[`${x},${z}`], x, y: 0, z });
      }
    m.frames = [];
    const add = (a: string, b: string) => m.frames.push({ id: `M${m.frames.length + 1}`, type: "frame", nodes: [id[a], id[b]], material: "Steel", section: "FSEC1" });
    for (const x of [0, 6]) {
      add(`${x},0`, `${x},3`);
      add(`${x},3`, `${x},6`);
    }
    add("0,3", "6,3");
    add("0,6", "6,6");
    m.supports = [];
    window.__osab!.open(m, "stories.json");
  });
}
const state = (page: Page) => page.evaluate(() => window.__osab!.state());

test("right-click a story: select, deselect and show only its objects", async ({ page }) => {
  await openFrame(page);
  await expandTree(page);
  const story = page.getByRole("tree", { name: "Model explorer" }).getByRole("treeitem", { name: "Story1", exact: true });
  await story.click({ button: "right" });
  await page.getByRole("menuitem", { name: "Select", exact: true }).click();
  let s = await state(page);
  expect(s.selection.frames.sort()).toEqual(["M1", "M3", "M5"]);
  // The joints at the story's level (joints 2 and 5, at z = 3).
  expect(s.selection.nodes.sort()).toEqual(["2", "5"]);
  await story.click({ button: "right" });
  await page.getByRole("menuitem", { name: "Deselect", exact: true }).click();
  expect((await state(page)).selection.frames).toEqual([]);
  await story.click({ button: "right" });
  await page.getByRole("menuitem", { name: "Show Only", exact: true }).click();
  s = await state(page);
  expect(s.hidden.frames.sort()).toEqual(["M2", "M4", "M6"]);
  // Hide and Show the story's objects.
  await story.click({ button: "right" });
  await page.getByRole("menuitem", { name: "Hide", exact: true }).click();
  expect((await state(page)).hidden.frames.sort()).toEqual(["M1", "M2", "M3", "M4", "M5", "M6"]);
  await story.click({ button: "right" });
  await page.getByRole("menuitem", { name: "Show", exact: true }).click();
  expect((await state(page)).hidden.frames.sort()).toEqual(["M2", "M4", "M6"]);
});

test("Preferences: sizes of texts, joint dots, lines and symbols, checked and kept", async ({ page }) => {
  await openFrame(page);
  const layerSize = () => page.evaluate(() => document.querySelector<HTMLElement>("[data-testid=viewport] div[style*='--lbl-size']")?.style.getPropertyValue("--lbl-size") ?? "");
  // At the zoom to fit, texts are at their smallest (8 px by default).
  await page.keyboard.press("Home");
  await expect.poll(layerSize).toBe("8px");

  await menu(page, "Options", "Preferences");
  const dlg = page.getByRole("dialog");
  await dlg.getByLabel("Smallest text").fill("16");
  await dlg.getByRole("button", { name: "OK" }).click();
  // A smallest size above the largest (12) is refused.
  await expect(dlg.locator(".error")).toContainText("the smallest not above the largest");
  await dlg.getByLabel("Largest text").fill("20");
  await dlg.getByLabel("Line thickness").fill("2");
  await dlg.getByLabel("Symbol size").fill("30");
  await dlg.getByLabel("Joint dot size").fill("4");
  await dlg.getByRole("button", { name: "OK" }).click();
  await expect(dlg).toBeHidden();
  const prefs = await page.evaluate(() => window.__osab!.prefs().sizes);
  expect(prefs).toEqual({ text: [16, 20], joint: 4, line: 2, symbol: 30 });
  await expect.poll(layerSize).toBe("16px");
  // Saved on this computer: the app opens with them.
  await page.reload();
  await page.waitForFunction(() => !!window.__osab);
  expect(await page.evaluate(() => window.__osab!.prefs().sizes)).toEqual(prefs);
  // Default Sizes puts them back.
  await menu(page, "Options", "Preferences");
  await dlg.getByRole("button", { name: "Default Sizes" }).click();
  await dlg.getByRole("button", { name: "OK" }).click();
  expect(await page.evaluate(() => window.__osab!.prefs().sizes)).toEqual({ text: [8, 12], joint: 3, line: 1, symbol: 20 });
});
