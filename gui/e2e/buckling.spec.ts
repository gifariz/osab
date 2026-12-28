// Buckling in the app, in the browser build: a portal under vertical loads with a
// buckling case; after the run the side panel offers the buckled shape with each mode's factor, and the factors table.

import { expect, test } from "@playwright/test";

import { menu, openApp } from "./helpers";

test("a buckling case's factors and shapes after a run", async ({ page }) => {
  await openApp(page);
  await page.evaluate(
    (m) => window.__osab!.open(m, "buckling.json"),
    {
      materials: [{ id: "S", E: 200e6, nu: 0.3 }],
      sections: [{ id: "R", A: 0.01, I22: 1e-5, I33: 1e-5, J: 1e-5 }],
      nodes: [{ id: "1" }, { id: "2", z: 3 }, { id: "3", x: 4, z: 3 }, { id: "4", x: 4 }],
      frames: [
        { id: "C1", type: "frame", nodes: ["1", "2"], material: "S", section: "R" },
        { id: "B1", type: "frame", nodes: ["2", "3"], material: "S", section: "R" },
        { id: "C2", type: "frame", nodes: ["4", "3"], material: "S", section: "R" },
      ],
      supports: [{ node: "1", fix: "fixed" }, { node: "4", fix: "fixed" }],
      load_patterns: [{ id: "P", node_loads: [{ node: "2", fz: -100 }, { node: "3", fz: -100 }] }],
      load_cases: [{ id: "P", loads: [{ pattern: "P", scale: 1 }] }],
      buckling_cases: [{ id: "BK", loads: [{ pattern: "P", scale: 1 }], modes: 3 }],
    },
  );
  await page.keyboard.press("F5");
  await expect(page.getByLabel("Results load case")).toBeVisible({ timeout: 60_000 });
  const factors = await page.evaluate(() => window.__osab!.state().results!.buckling!.map((b) => [b.id, b.modes.length, b.modes[0].factor > 0]));
  expect(factors).toEqual([["BK", 3, true]]);
  // The buckled shape in the view: the mode list names each factor.
  await page.getByRole("radio", { name: "Buckled shape" }).check();
  await expect(page.getByLabel("Buckling mode", { exact: true }).locator("option").first()).toHaveText(/^Mode 1: factor \d/);
  await page.getByLabel("Buckling mode", { exact: true }).selectOption("2");
  expect(await page.evaluate(() => window.__osab!.state().display.bucklingMode)).toBe(2);
  // The factors table.
  await menu(page, "Display", "Tables");
  await expect(page.getByRole("dialog").getByText("Buckling Factors")).toBeVisible();
});
