// The view keeps its size while the mouse moves over objects: the status bar's text changes with the object under
// the mouse, and a status bar a pixel taller or shorter resized the view, which clears and redraws it (a flicker,
// worst on a deformed shape with contours).

import { expect, test } from "@playwright/test";

import { bench, openApp } from "./helpers";

test("hovering over a deformed shape with contours does not resize the view", async ({ page }) => {
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "b24.json"), bench("b24_slab_on_columns", "model.json"));
  await page.keyboard.press("F5");
  await expect(page.getByRole("status")).toContainText("Analysis complete");
  await page.getByLabel("Deformed shape").check();
  await page.getByLabel("Area contours").selectOption("UZ");
  const canvas = page.locator("[data-testid=viewport] canvas").first();
  const box = (await canvas.boundingBox())!;
  await page.evaluate(() => {
    const c = document.querySelector("[data-testid=viewport] canvas") as HTMLCanvasElement;
    const w = window as unknown as { __resized: number };
    w.__resized = 0;
    new MutationObserver(() => w.__resized++).observe(c, { attributes: true, attributeFilter: ["width", "height"] });
  });
  let hovered = 0;
  for (let i = 0; i < 60; i++) {
    await page.mouse.move(box.x + box.width * (0.3 + (0.4 * i) / 60), box.y + box.height * (0.45 + 0.05 * Math.sin(i / 5)));
    if (await page.evaluate(() => window.__osab!.state().hover !== null)) hovered++;
  }
  expect(hovered).toBeGreaterThan(20);
  expect(await page.evaluate(() => (window as unknown as { __resized: number }).__resized)).toBe(0);
});
