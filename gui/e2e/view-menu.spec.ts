// The View menu: the views first, the rest in submenus; Measure Distance is here,
// no longer in Draw.

import { expect, test } from "@playwright/test";

import { openApp } from "./helpers";

test("the View menu: the views, then Zoom, Multiple Views, Show / Hide Objects, Show in View and Panels", async ({ page }) => {
  await openApp(page);
  const open = (title: string) => page.locator(".menubar").getByRole("button", { name: title, exact: true }).click();
  await open("View");
  const top = (await page.getByRole("menuitem").locator(".label").allTextContents()).map((s) => s.trim());
  expect(top).toEqual([
    "3D View",
    "Parallel 3D View (No Perspective)",
    "Plan View",
    "Elevation X-Z",
    "Elevation Y-Z",
    "Next Story / Grid Line",
    "Previous Story / Grid Line",
    "Zoom",
    "Multiple Views",
    "Show / Hide Objects",
    "Show in View",
    "Panels",
    "Set Display Options…",
    "Measure Distance",
  ]);
  const sub = async (name: string) => {
    await page.locator(".menubar").getByRole("menuitem", { name, exact: true }).hover();
    return (await page.getByRole("menu", { name }).locator(".label").allTextContents()).map((s) => s.trim());
  };
  expect(await sub("Zoom")).toEqual(["Zoom to Fit", "Zoom In One Step", "Zoom Out One Step"]);
  expect(await sub("Multiple Views")).toEqual(["Add View", "Close View", "Views as Tabs"]);
  expect(await sub("Show / Hide Objects")).toEqual(["Hide Selection", "Show Only Selection", "Invert Visibility", "Restore Previous Visibility", "Show All"]);
  expect(await sub("Show in View")).toEqual(["Show Grid", "Show Labels", "Show Local Axes", "Extrude Frames and Areas", "Show Analysis Mesh"]);
  expect(await sub("Panels")).toEqual(["Toolbars…", "Side Panel", "Model Explorer"]);
  // Measure Distance from the View menu; the Draw menu no longer has it.
  await page.getByRole("menuitem", { name: /Measure Distance/ }).click();
  expect(await page.evaluate(() => window.__osab!.state().tool)).toBe("measure");
  await open("Draw");
  await expect(page.getByRole("menuitem", { name: /Measure/ })).toHaveCount(0);
});
