// One part of the app is active at a time: the window clicked last, or the view.
// A click in the view makes the open windows inactive (still shown, title bar dimmed): Esc then acts in the view
// and closes no window; a click in a window makes it the active one again.

import { expect, test } from "@playwright/test";

import { bench, menu, openApp } from "./helpers";

test("a click in the view makes the windows inactive; Esc closes only the active window", async ({ page }) => {
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "b05.json"), bench("b05_portal_frame", "model.json"));
  await menu(page, "Define", "Materials");
  await menu(page, "Define", "Frame Sections");
  const mats = page.getByRole("dialog", { name: "Materials" });
  const secs = page.getByRole("dialog", { name: "Frame Sections" });
  // Two windows: the one opened last is active, the other inactive.
  await expect(secs).not.toHaveClass(/inactive/);
  await expect(mats).toHaveClass(/inactive/);

  // A field of the window has the keyboard; a click in the view takes it and makes both windows inactive.
  await secs.getByLabel("Name", { exact: true }).click();
  const view = (await page.getByTestId("viewport").boundingBox())!;
  await page.mouse.click(view.x + 12, view.y + view.height - 12);
  await expect(secs).toHaveClass(/inactive/);
  await expect(mats).toHaveClass(/inactive/);
  await page.evaluate(() => window.__osab!.state().select([{ kind: "node", id: "1" }], "replace"));
  // Esc acts in the view (the selection goes), and both windows stay.
  await page.keyboard.press("Escape");
  await expect(secs).toBeVisible();
  await expect(mats).toBeVisible();
  expect((await page.evaluate(() => window.__osab!.state().selection)).nodes).toEqual([]);

  // A click in a window makes it active; Esc closes it, and the window behind is the active one.
  // Its title bar's top left corner shows beside the front window (a new window opens lower and to the right).
  await mats.locator(".dialog-title").click({ position: { x: 10, y: 6 } });
  await expect(mats).not.toHaveClass(/inactive/);
  await expect(secs).toHaveClass(/inactive/);
  await page.keyboard.press("Escape");
  await expect(mats).toHaveCount(0);
  await expect(secs).not.toHaveClass(/inactive/);
  await page.keyboard.press("Escape");
  await expect(page.getByRole("dialog")).toHaveCount(0);
});
