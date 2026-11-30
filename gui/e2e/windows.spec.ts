// Windows (ROADMAP 19d): menu windows are not modal; several stay open while the view is used, each moved by its
// title bar and resized by its corner, the one clicked in front; Esc closes the front one. A side panel pane goes
// into a window of its own and back.

import { expect, test } from "@playwright/test";

import { bench, menu, openApp } from "./helpers";

test("two windows open at once, moved, brought to the front, closed by Esc; the view works meanwhile", async ({ page }) => {
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "b05.json"), bench("b05_portal_frame", "model.json"));
  await menu(page, "Define", "Materials");
  const mats = page.getByRole("dialog", { name: "Materials" });
  const secs = page.getByRole("dialog", { name: "Frame Sections" });
  await expect(mats).toBeVisible();
  const z = async (d: typeof mats) => Number(await d.evaluate((el) => getComputedStyle(el).zIndex));
  expect(await mats.evaluate((el) => getComputedStyle(el).resize)).toBe("both");

  // Drag the Materials window by its title bar.
  const title = mats.locator(".dialog-title");
  const before = (await mats.boundingBox())!;
  const t = (await title.boundingBox())!;
  await page.mouse.move(t.x + 40, t.y + t.height / 2);
  await page.mouse.down();
  await page.mouse.move(t.x + 40 - 250, t.y + t.height / 2 + 60, { steps: 6 });
  await page.mouse.up();
  const after = (await mats.boundingBox())!;
  expect(Math.round(after.x - before.x)).toBe(-250);
  expect(Math.round(after.y - before.y)).toBe(60);
  // A second window in front; clicking the first brings it to the front.
  await menu(page, "Define", "Frame Sections");
  await expect(secs).toBeVisible();
  await expect(mats).toBeVisible();
  expect(await z(secs)).toBeGreaterThan(await z(mats));
  await mats.locator(".dialog-title span").first().click();
  expect(await z(mats)).toBeGreaterThan(await z(secs));

  // The view and its shortcuts work while both are open.
  await page.getByRole("button", { name: "Plan", exact: true }).click();
  expect((await page.evaluate(() => window.__osab!.state().view)).kind).toBe("plan");
  await page.keyboard.press("Control+d");
  expect(await page.evaluate(() => window.__osab!.state().display.options.grid)).toBe(true);

  // Esc closes the front window only; opened again, it is where it was moved to.
  await mats.locator(".dialog-title span").first().click();
  await page.keyboard.press("Escape");
  await expect(mats).toHaveCount(0);
  await expect(secs).toBeVisible();
  await menu(page, "Define", "Materials");
  expect(Math.round((await mats.boundingBox())!.x)).toBe(Math.round(after.x));
  await mats.getByRole("button", { name: "Close", exact: true }).click();
  await secs.getByRole("button", { name: "Close", exact: true }).click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("a side panel pane in a window of its own, and back", async ({ page }) => {
  await openApp(page);
  await page.getByRole("button", { name: "Put Properties in a window of its own" }).click();
  const props = page.getByRole("region", { name: "Properties" });
  await expect(props).toHaveClass(/floating-pane/);
  await expect(props).toContainText("Select an object to see and edit its properties.");
  expect(await page.evaluate(() => window.__osab!.prefs().paneFloat)).toEqual(["properties"]);
  // Moved by its title bar.
  const head = props.locator(".floating-pane-head");
  const b = (await head.boundingBox())!;
  await page.mouse.move(b.x + 30, b.y + b.height / 2);
  await page.mouse.down();
  await page.mouse.move(b.x + 130, b.y + b.height / 2 + 40, { steps: 5 });
  await page.mouse.up();
  const box = await page.evaluate(() => window.__osab!.prefs().paneBoxes.properties);
  expect(Math.abs(box.x - b.x - 100)).toBeLessThan(3);
  await page.getByRole("button", { name: "Put Properties back in the side panel" }).click();
  await expect(page.getByRole("region", { name: "Properties" })).not.toHaveClass(/floating-pane/);
});
