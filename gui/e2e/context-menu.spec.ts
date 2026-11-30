// Right clicks in the view: on an object, its properties window; on empty space or while drawing, the view's
// menu (finish or cancel the drawing, stories and grid, what is shown). Enter and Esc end a drawing chain.

import { expect, test } from "@playwright/test";

import { clickAt, fill, menu, openApp, screen, elevation, newModelSteps } from "./helpers";

test.beforeEach(async ({ page }) => {
  await openApp(page);
  // New model: two 6 m bays in X, one in Y, one 4 m story.
  await menu(page, "File", "New Model");
  await newModelSteps(page);
  await fill(page, "X grid spacings", "6, 6");
  await fill(page, "Y grid spacings", "6");
  await fill(page, "Story heights", "4");
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  await elevation(page, "X-Z");
});

const state = (page: import("@playwright/test").Page) => page.evaluate(() => window.__osab!.state());

test("Enter ends a frame chain and a right click while drawing offers Finish and Cancel", async ({ page }) => {
  await page.getByRole("button", { name: "╱ Frame" }).click();
  const before = (await state(page)).model.frames.length;
  await clickAt(page, [0, 0, 4]);
  await clickAt(page, [6, 0, 4]);
  await clickAt(page, [12, 0, 4]);
  await page.keyboard.press("Enter");
  let s = await state(page);
  expect(s.chainStart).toBeNull();
  expect(s.model.frames.length).toBe(before + 2);

  // A new chain: one member, then right click > Finish Drawing.
  await clickAt(page, [0, 0, 0]);
  await clickAt(page, [0, 0, 4]);
  await clickAt(page, [6, 0, 2], "right");
  const ctx = page.locator(".context-menu");
  await expect(ctx.getByRole("menuitem", { name: "Finish Drawing (Enter)" })).toBeVisible();
  await expect(ctx.getByRole("menuitem", { name: "Cancel Drawing (Esc)" })).toBeVisible();
  await ctx.getByRole("menuitem", { name: "Finish Drawing (Enter)" }).click();
  s = await state(page);
  expect(s.chainStart).toBeNull();
  expect(s.model.frames.length).toBe(before + 3);
  expect(s.tool).toBe("frame");

  // Esc closes an open menu and nothing else; Esc again ends the chain.
  await clickAt(page, [6, 0, 0]);
  await clickAt(page, [6, 0, 2], "right");
  await expect(ctx).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(ctx).toHaveCount(0);
  expect((await state(page)).chainStart).not.toBeNull();
  await page.keyboard.press("Escape");
  expect((await state(page)).chainStart).toBeNull();
});

test("a right click on an object opens its properties; on empty space, the view's menu", async ({ page }) => {
  // One beam to click on.
  await page.getByRole("button", { name: "╱ Frame" }).click();
  await clickAt(page, [0, 0, 4]);
  await clickAt(page, [6, 0, 4]);
  await page.keyboard.press("Escape");
  await page.keyboard.press("Escape");
  const beam = (await state(page)).model.frames.at(-1)!.id;
  expect((await state(page)).tool).toBe("select");

  await clickAt(page, [3, 0, 4], "right");
  const dlg = page.getByRole("dialog", { name: `Beam ${beam}` });
  await expect(dlg).toBeVisible();
  await expect(dlg.getByLabel("Assignments and loads")).toBeVisible();
  await expect(dlg.getByRole("combobox", { name: "Section" })).toBeVisible();
  await dlg.getByRole("button", { name: "Close", exact: true }).click();
  await expect(dlg).toHaveCount(0);

  // Empty space: the view's menu. Select the beam, hide it, restore, invert.
  await clickAt(page, [3, 0, 4]);
  expect((await state(page)).selection.frames).toEqual([beam]);
  const ctx = page.locator(".context-menu");
  const rightClickEmpty = async () => {
    const p = await screen(page, [9, 0, 1.5]);
    await page.mouse.click(p.x, p.y, { button: "right" });
    await expect(ctx).toBeVisible();
  };
  await rightClickEmpty();
  await expect(ctx.getByRole("menuitem", { name: "Finish Drawing (Enter)" })).toHaveCount(0);
  // Options are ticked as in the menu bar: Show Grid is off by default, on after a click.
  await expect(ctx.getByRole("menuitem", { name: "Show Grid" })).not.toContainText("✓");
  await ctx.getByRole("menuitem", { name: "Show Grid" }).click();
  expect((await state(page)).display.options.grid).toBe(true);
  await rightClickEmpty();
  await expect(ctx.getByRole("menuitem", { name: "Show Grid" })).toContainText("✓");
  await ctx.getByRole("menuitem", { name: "Hide Selection" }).click();
  expect((await state(page)).hidden.frames).toEqual([beam]);

  await rightClickEmpty();
  await ctx.getByRole("menuitem", { name: "Restore Previous Visibility" }).click();
  expect((await state(page)).hidden.frames).toEqual([]);
  // Restoring again goes forward to the beam hidden.
  await rightClickEmpty();
  await ctx.getByRole("menuitem", { name: "Restore Previous Visibility" }).click();
  expect((await state(page)).hidden.frames).toEqual([beam]);

  // Invert: the beam shows, everything else hides.
  await rightClickEmpty();
  await ctx.getByRole("menuitem", { name: "Invert Visibility" }).click();
  const s = await state(page);
  expect(s.hidden.frames).toEqual([]);
  // The joints were shown (the beam alone was hidden): now they hide.
  expect(s.hidden.nodes.length).toBe(s.model.nodes.length);
  await rightClickEmpty();
  await ctx.getByRole("menuitem", { name: "Show All" }).click();
  expect((await state(page)).hidden.frames).toEqual([]);
  expect((await state(page)).hidden.nodes).toEqual([]);
});
