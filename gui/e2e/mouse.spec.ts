// Mouse (ROADMAP 19f): Shift + middle drag rotates the 3D view; the middle button alone pans.

import { expect, test } from "@playwright/test";

import { bench, openApp } from "./helpers";

test("Shift + middle drag rotates the 3D view, middle drag alone pans", async ({ page }) => {
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "b10.json"), bench("b10_space_frame", "model.json"));
  await page.keyboard.press("Home");
  // Parallel projection: a pan keeps every screen vector.
  await page.locator(".toolbar").getByRole("button", { name: "Iso" }).click();
  // The screen vector between two joints: a pan keeps it, a rotation turns or stretches it.
  const vec = () =>
    page.evaluate(() => {
      const a = window.__osab!.project([0, 0, 0])!;
      const b = window.__osab!.project([0, 0, 4])!;
      return [b.x - a.x, b.y - a.y];
    });
  const box = (await page.locator("canvas").first().boundingBox())!;
  const [cx, cy] = [box.x + box.width / 2, box.y + box.height / 2];
  const drag = async (shift: boolean) => {
    await page.mouse.move(cx, cy);
    if (shift) await page.keyboard.down("Shift");
    await page.mouse.down({ button: "middle" });
    await page.mouse.move(cx + 120, cy + 40, { steps: 8 });
    await page.mouse.up({ button: "middle" });
    if (shift) await page.keyboard.up("Shift");
  };
  const v0 = await vec();
  await drag(false);
  const v1 = await vec();
  expect(Math.hypot(v1[0] - v0[0], v1[1] - v0[1])).toBeLessThan(1);
  await drag(true);
  const v2 = await vec();
  expect(Math.hypot(v2[0] - v1[0], v2[1] - v1[1])).toBeGreaterThan(2);
});
