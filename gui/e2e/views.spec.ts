// Several views of the model (ROADMAP 19e): views side by side, each with its own view (plan, elevation, 3D), the
// one clicked active (the toolbar's view buttons act on it); or as tabs; closed again.

import { expect, test } from "@playwright/test";

import { bench, clickAt, menu, openApp } from "./helpers";

test("two views side by side, each its own view; the active one follows clicks; as tabs; closed", async ({ page }) => {
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "b24.json"), bench("b24_slab_on_columns", "model.json"));
  const state = () => page.evaluate(() => window.__osab!.state());
  await page.getByRole("button", { name: "Plan", exact: true }).click();
  await menu(page, "View", "Add View");
  await expect(page.getByRole("region", { name: "View 1" })).toBeVisible();
  await expect(page.getByRole("region", { name: "View 2" })).toBeVisible();
  let s = await state();
  expect(s.views.map((v) => v.kind)).toEqual(["plan", "3d"]);
  expect(s.activeView).toBe(1);
  await expect(page.locator("[data-testid=viewport]")).toHaveCount(2);

  // The toolbar acts on the active view: view 2 to an elevation, view 1 stays a plan.
  await page.getByRole("button", { name: "Elevation", exact: true }).click();
  s = await state();
  expect(s.views.map((v) => v.kind)).toEqual(["plan", "elev-xz"]);
  // A click in view 1 makes it active; selecting there works.
  await page.getByRole("region", { name: "View 1" }).locator(".view-head").click();
  expect((await state()).activeView).toBe(0);
  const col = (await state()).model.nodes.find((n) => n.z > 0)!;
  await clickAt(page, [col.x, col.y, col.z]);
  expect((await state()).selection.nodes.length + (await state()).selection.frames.length + (await state()).selection.areas.length).toBeGreaterThan(0);

  // As tabs: one view at a time.
  await menu(page, "View", "Views as Tabs");
  const tabs = page.getByRole("tablist", { name: "Views" });
  await expect(tabs.getByRole("tab")).toHaveCount(2);
  await expect(page.locator("[data-testid=viewport]")).toHaveCount(1);
  await tabs.getByRole("tab").nth(1).click();
  expect((await state()).activeView).toBe(1);
  await expect(page.getByText("Elevation View - 1").first()).toBeVisible();

  // Close View leaves one view.
  await menu(page, "View", "Close View");
  s = await state();
  expect(s.views).toHaveLength(1);
  expect(s.view.kind).toBe("plan");
  await expect(page.locator("[data-testid=viewport]")).toHaveCount(1);
});
