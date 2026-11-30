// View > Toolbars (docs/GUI_HANDOFF.md item 7): groups shown or hidden, button texts on or off, groups shrunk.

import { expect, test } from "@playwright/test";

import { menu, openApp } from "./helpers";

test("toolbar groups are hidden and shrunk, and the buttons can show icons only", async ({ page }) => {
  await openApp(page);
  const bar = page.locator(".toolbar");
  if (process.env.OSAB_SHOTS) await bar.screenshot({ path: `${process.env.OSAB_SHOTS}/toolbar.png` });
  // Every button has an icon; the texts show by default (the leading symbol is now the icon).
  await expect(bar.locator("button.tool:not(.tool-shrink)").first().locator("svg")).toBeVisible();
  await expect(bar.getByRole("button", { name: "⬚ Select" })).toHaveText("Select");

  await menu(page, "View", "Toolbars");
  const dlg = page.getByRole("dialog");
  await dlg.getByLabel("Results", { exact: true }).uncheck();
  await expect(bar.locator('[data-group="results"]')).toHaveCount(0);
  await dlg.getByLabel("Show button texts (off: icons only)").uncheck();
  await expect(bar.getByRole("button", { name: "⬚ Select" })).toHaveText("");
  await dlg.getByRole("button", { name: "Show everything again" }).click();
  await expect(bar.locator('[data-group="results"]')).toHaveCount(1);
  await expect(bar.getByRole("button", { name: "⬚ Select" })).toHaveText("Select");
  await dlg.getByRole("button", { name: "Close", exact: true }).click();

  // Shrinking the view group leaves its active button (3D) and the expand button.
  await bar.getByRole("button", { name: "Shrink the Views buttons" }).click();
  await expect(bar.locator('[data-group="view"] button.tool:not(.tool-shrink):not(.tool-drop)')).toHaveCount(1);
  await bar.getByRole("button", { name: "Show all Views buttons" }).click();
  await expect(bar.locator('[data-group="view"] button.tool:not(.tool-shrink):not(.tool-drop)')).toHaveCount(10);
  // Kept with the preferences.
  expect(await page.evaluate(() => window.__osab!.prefs().toolbarShrunk)).toEqual([]);
});
