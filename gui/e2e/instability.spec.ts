// Run results in the app (docs/GUI_HANDOFF.md item 6): joints without stiffness are named in a warning,
// highlighted in the view and listed in a table; Analysis Options can stop the run instead.

import { expect, test } from "@playwright/test";

import { chooseTables, menu, openApp } from "./helpers";

/** A column pinned at its base (its rotations there are held by nothing) with a load at the top. */
const model = {
  units: { force: "kN", length: "m" },
  materials: [{ id: "S", E: 200000000, nu: 0.3 }],
  sections: [{ id: "C", A: 0.01, I22: 0.0001, I33: 0.0001, J: 0.0001 }],
  nodes: [
    { id: "1", x: 0, y: 0, z: 0 },
    { id: "2", x: 0, y: 0, z: 3 },
  ],
  frames: [{ id: "M1", type: "frame", nodes: ["1", "2"], material: "S", section: "C" }],
  supports: [{ node: "1", fix: ["ux", "uy", "uz"] }],
  load_patterns: [{ id: "P", type: "other", node_loads: [{ node: "2", fz: -10 }] }],
  load_cases: [{ id: "P", loads: [{ pattern: "P", scale: 1 }] }],
};

test("unstable joints are named, highlighted and listed; Analysis Options can stop the run", async ({ page }) => {
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "unstable.json"), model);
  await page.keyboard.press("F5");
  await expect(page.getByText(/3 joint directions have \(almost\) no stiffness/)).toBeVisible();
  await expect(page.getByText(/1 rx \(1[56]\.\d digits lost\)/)).toBeVisible();
  expect((await page.evaluate(() => window.__osab!.state().highlight)).nodes).toEqual(["1"]);
  // The table lists every direction.
  await menu(page, "Display", "Tables");
  await chooseTables(page, ["Unstable Joints"]);
  const table = page.getByRole("dialog").getByTestId("table-unstableJoints");
  await expect(table.locator("tbody tr")).toHaveCount(3);
  await expect(table.locator("tbody tr").first()).toContainText("rx");
  await page.getByRole("dialog").getByRole("button", { name: "Close", exact: true }).click();

  // Stop instead: the run ends with the solver's message and no results.
  await menu(page, "Analyze", "Analysis Options");
  const dlg = page.getByRole("dialog");
  await dlg.getByLabel("Stop the analysis").check();
  await dlg.getByRole("button", { name: "OK", exact: true }).click();
  expect((await page.evaluate(() => window.__osab!.state().model)).on_instability).toBe("stop");
  await page.keyboard.press("F5");
  await expect(page.getByText(/unstable/i).first()).toBeVisible();
  expect(await page.evaluate(() => window.__osab!.state().results)).toBeNull();
});
