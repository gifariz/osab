// The deformed shape's options: Wire shadow (the undeformed model) and Cubic curve,
// both off by default, preferences kept on this computer, shown with deformed, mode and buckling shapes only; a
// deformed shape can be animated as a mode shape is.

import { expect, test } from "@playwright/test";

import { bench, openApp } from "./helpers";

test("Wire shadow and Cubic curve: off by default, preferences shown with deformed and mode shapes only", async ({ page }) => {
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "b05.json"), bench("b05_portal_frame", "model.json"));
  await page.keyboard.press("F5");
  await expect(page.getByText(/Analysis complete/)).toBeVisible();
  // A run shows the deformed shape: both options there, unticked.
  expect(await page.evaluate(() => window.__osab!.state().display.mode)).toBe("deformed");
  const undeformed = page.getByLabel("Wire shadow", { exact: true });
  const cubic = page.getByLabel("Cubic curve", { exact: true });
  await expect(undeformed).not.toBeChecked();
  await expect(cubic).not.toBeChecked();
  // A load case's deformed shape can be animated (as a mode shape), off by default.
  const animate = page.getByLabel("Animate", { exact: true });
  await expect(animate).not.toBeChecked();
  await animate.check();
  expect(await page.evaluate(() => window.__osab!.state().display.animateDeformed)).toBe(true);
  await animate.uncheck();
  await undeformed.check();
  await cubic.check();
  expect(await page.evaluate(() => [window.__osab!.prefs().showUndeformed, window.__osab!.prefs().cubicCurve])).toEqual([true, true]);
  // Mode shapes show them too; member forces draw no deformed shape: no options there.
  await page.evaluate(() => window.__osab!.state().setDisplay({ mode: "modes" }));
  await expect(cubic).toBeChecked();
  await page.evaluate(() => window.__osab!.state().setDisplay({ mode: "forces" }));
  await expect(undeformed).toHaveCount(0);
  await expect(cubic).toHaveCount(0);
  // Kept after a reload.
  await page.reload();
  await page.waitForFunction(() => !!window.__osab);
  expect(await page.evaluate(() => [window.__osab!.prefs().showUndeformed, window.__osab!.prefs().cubicCurve])).toEqual([true, true]);
});
