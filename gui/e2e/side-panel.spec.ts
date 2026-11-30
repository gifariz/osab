// The side panel (ROADMAP 19b, 19c): hidden and shown again; panes stacked or as tabs, each moved on its own;
// stacked panes fold; the Results pane with the results tree.

import { expect, test } from "@playwright/test";

import { bench, menu, openApp } from "./helpers";

test("the side panel hides and shows again, by its button and by the View menu", async ({ page }) => {
  await openApp(page);
  const panel = page.locator("aside.side-panel");
  await expect(panel).toBeVisible();
  await page.getByRole("button", { name: "Hide the side panel" }).click();
  await expect(panel).toHaveCount(0);
  expect(await page.evaluate(() => window.__osab!.prefs().panelHidden)).toBe(true);
  await page.getByRole("button", { name: "Show the side panel" }).click();
  await expect(panel).toBeVisible();
  await menu(page, "View", "Side Panel");
  await expect(panel).toHaveCount(0);
  await menu(page, "View", "Side Panel");
  await expect(panel).toBeVisible();
});

test("the Results tab holds the results' display: case, what is shown, scale; a hint before a run", async ({ page }) => {
  await openApp(page);
  await page.evaluate(() => window.__osab!.prefs().set({ paneTabs: ["model", "properties", "results"] }));
  await page.evaluate((m) => window.__osab!.open(m, "b05.json"), bench("b05_portal_frame", "model.json"));
  await page.getByRole("tab", { name: "Results" }).click();
  await expect(page.getByText("Run the analysis (F5) to see the results here.")).toBeVisible();
  if (process.env.OSAB_SHOTS) await page.locator("aside.side-panel").screenshot({ path: `${process.env.OSAB_SHOTS}/tabs.png` });
  // After a run the Results tab is the one shown, with the case and the display.
  await page.getByRole("tab", { name: "Model" }).click();
  await page.keyboard.press("F5");
  await expect(page.getByText(/Analysis complete/)).toBeVisible();
  await expect(page.getByRole("tab", { name: "Results" })).toHaveAttribute("aria-selected", "true");
  await page.getByLabel("Member forces").check();
  expect(await page.evaluate(() => window.__osab!.state().display.mode)).toBe("forces");
  // The Properties tab keeps the selection's properties only.
  await page.getByRole("tab", { name: "Properties" }).click();
  await expect(page.getByLabel("Member forces")).toHaveCount(0);
  await expect(page.getByText("Select an object to see and edit its properties.")).toBeVisible();
  await page.evaluate(() => window.__osab!.prefs().set({ paneTabs: [] }));
});

test("panes of the stacked panel fold to their header and open again", async ({ page }) => {
  await openApp(page);
  const tree = page.getByRole("tree", { name: "Model explorer" });
  await expect(tree).toBeVisible();
  await page.getByRole("button", { name: "Fold Model" }).click();
  await expect(tree).toHaveCount(0);
  await expect(page.getByRole("button", { name: "Open Model" })).toHaveAttribute("aria-expanded", "false");
  await page.getByRole("button", { name: "Open Model" }).click();
  await expect(tree).toBeVisible();
  expect(await page.evaluate(() => window.__osab!.prefs().panesFolded)).toEqual([]);
});

test("each pane moves between the stack and the tabs; the Results pane stacks too", async ({ page }) => {
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "b05.json"), bench("b05_portal_frame", "model.json"));
  // Stacked by default: Model, Properties and Results.
  const results = page.getByRole("region", { name: "Results" });
  await expect(results).toBeVisible();
  await expect(page.getByRole("button", { name: "Fold Results" })).toHaveAttribute("aria-expanded", "true");
  await expect(page.getByRole("tab")).toHaveCount(0);

  // Properties to the tabs: a tab place below Model (the stack keeps Model and Results).
  await page.getByRole("button", { name: "Move Properties to the tabs" }).click();
  await expect(page.getByRole("tab", { name: "Properties" })).toBeVisible();
  await expect(page.getByRole("region", { name: "Model" })).toBeVisible();
  // Results to the tabs too: two tabs, one shown at a time.
  await page.getByRole("button", { name: "Move Results to the tabs" }).click();
  await expect(page.getByRole("tab")).toHaveCount(2);
  await page.getByRole("tab", { name: "Results" }).click();
  await expect(page.getByText("Run the analysis (F5) to see the results here.")).toBeVisible();
  expect(await page.evaluate(() => window.__osab!.prefs().paneTabs)).toEqual(["properties", "results"]);

  // Results back to the stack, folded: a run opens it, with the case and the display.
  await page.getByRole("button", { name: "Move Results back to the stack" }).click();
  await expect(page.getByRole("tab")).toHaveCount(1);
  await page.getByRole("button", { name: "Fold Results" }).click();
  await page.keyboard.press("F5");
  await expect(page.getByText(/Analysis complete/)).toBeVisible();
  await expect(page.getByRole("button", { name: "Fold Results" })).toBeVisible();
  await expect(results.getByLabel("Member forces")).toBeVisible();
  // The line between Model and Results drags.
  const split = page.getByRole("separator", { name: "Split between Model and Results" });
  await expect(split).toBeVisible();
  const before = (await results.boundingBox())!.height;
  const box = (await split.boundingBox())!;
  await page.mouse.move(box.x + box.width / 2, box.y + 2);
  await page.mouse.down();
  await page.mouse.move(box.x + box.width / 2, box.y - 60, { steps: 5 });
  await page.mouse.up();
  expect((await results.boundingBox())!.height).toBeGreaterThan(before + 30);

  // Every pane stacked again with the layout button's two steps.
  await page.getByRole("button", { name: "Show as tabs" }).click();
  await expect(page.getByRole("tab")).toHaveCount(3);
  await page.getByRole("button", { name: "Show the explorer above the properties" }).click();
  await expect(page.getByRole("tab")).toHaveCount(0);
});
