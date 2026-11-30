// The lists beside the Plan and Elevation toolbar buttons (ROADMAP 19q, 19r): a plan at a chosen story; one
// Elevation button whose list switches between X-Z and Y-Z and picks the grid line.

import { expect, test } from "@playwright/test";

import { fill, menu, openApp, newModelSteps } from "./helpers";

test("the Plan list picks a story; the Elevation list switches direction and picks a grid line", async ({ page }) => {
  await openApp(page);
  await menu(page, "File", "New Model");
  await newModelSteps(page);
  await fill(page, "X grid spacings", "6, 6");
  await fill(page, "Y grid spacings", "5");
  await fill(page, "Story heights", "4, 3");
  await page.getByRole("dialog").getByRole("button", { name: "OK" }).click();
  const grid = await page.evaluate(() => window.__osab!.state().model.gui!.grid!);
  const view = () => page.evaluate(() => window.__osab!.state().view);

  // Plan: the stories top down, each with its level; the one shown is ticked.
  await page.getByRole("button", { name: "Choose a story" }).click();
  const plans = page.getByRole("menu", { name: "Plan views" });
  const rows = plans.getByRole("menuitemradio");
  await expect(rows).toHaveCount(grid.stories.length);
  await expect(rows.first()).toContainText(grid.stories.at(-1)!.label);
  await expect(rows.first()).toContainText("Z = 7");
  await rows.nth(1).click();
  await expect(plans).toHaveCount(0);
  expect(await view()).toEqual({ kind: "plan", at: grid.stories.at(-2)!.z });
  await page.getByRole("button", { name: "Choose a story" }).click();
  await expect(rows.nth(1)).toHaveAttribute("aria-checked", "true");
  await page.keyboard.press("Escape");
  await expect(plans).toHaveCount(0);

  // Elevation: X-Z first (lines of constant Y); the switch turns the view to Y-Z at the first X line.
  await page.getByRole("button", { name: "Elevation", exact: true }).click();
  expect(await view()).toEqual({ kind: "elev-xz", at: grid.y[0].coord });
  await page.getByRole("button", { name: "Choose a grid line" }).click();
  const elevs = page.getByRole("menu", { name: "Elevation views" });
  await expect(elevs.getByRole("menuitemradio")).toHaveCount(grid.y.length);
  await elevs.getByRole("radio", { name: /^Y-Z/ }).click();
  expect(await view()).toEqual({ kind: "elev-yz", at: grid.x[0].coord });
  await expect(elevs.getByRole("menuitemradio")).toHaveCount(grid.x.length);
  await elevs.getByRole("menuitemradio", { name: new RegExp(`^${grid.x[2].label}`) }).click();
  expect(await view()).toEqual({ kind: "elev-yz", at: grid.x[2].coord });

  // The Elevation button opens the direction shown last.
  await page.getByRole("button", { name: "Plan", exact: true }).click();
  await page.getByRole("button", { name: "Elevation", exact: true }).click();
  expect((await view()).kind).toBe("elev-yz");
});
