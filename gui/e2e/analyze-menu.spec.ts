// The Analyze menu: the settings, then Load Cases to Run with the run and its
// checks, then deleting results (all of them, or the derived ones).

import { expect, test } from "@playwright/test";

import { openApp } from "./helpers";

test("the Analyze menu's order, and Delete All Results", async ({ page }) => {
  await openApp(page);
  await page.evaluate(
    (m) => window.__osab!.open(m, "analyze.json"),
    {
      materials: [{ id: "S", E: 200e6, nu: 0.3 }],
      sections: [{ id: "R", A: 0.01, I22: 1e-5, I33: 2e-5, J: 1e-5 }],
      nodes: [{ id: "1" }, { id: "2", x: 6 }],
      supports: [{ node: "1", fix: "fixed" }],
      frames: [{ id: "F1", type: "frame", nodes: ["1", "2"], material: "S", section: "R" }],
      load_patterns: [{ id: "P", node_loads: [{ node: "2", fz: -10 }] }],
      load_cases: [{ id: "P", loads: [{ pattern: "P", scale: 1 }] }],
    },
  );
  const open = () => page.locator(".menubar").getByRole("button", { name: "Analyze", exact: true }).click();
  await open();
  const names = (await page.getByRole("menuitem").allTextContents()).map((s) => s.replace(/\s+\S*(Ctrl|F\d)\S*$/, "").trim());
  const at = (label: string) => names.findIndex((n) => n === label || n.startsWith(`${label}…`) || (label.includes(" ") && n.startsWith(label)));
  const order = ["Analysis Options", "Other Options", "Load Cases to Run", "Run", "Check Model", "Analysis Messages", "Run Log", "Delete All Results", "Delete Derived Results"];
  const where = order.map(at);
  expect(where.every((i) => i >= 0), JSON.stringify(names)).toBe(true);
  expect([...where].sort((a, b) => a - b)).toEqual(where);
  expect(at("Run")).toBe(at("Load Cases to Run") + 1);
  // Nothing to delete before a run.
  await expect(page.getByRole("menuitem", { name: /Delete All Results/ })).toBeDisabled();
  await open(); // closes it

  await page.keyboard.press("F5");
  await expect(page.getByRole("status")).toContainText("Analysis complete");
  await open();
  await page.getByRole("menuitem", { name: /Delete All Results/ }).click();
  await expect.poll(() => page.evaluate(() => window.__osab!.state().results?.cases.length ?? 0)).toBe(0);
});
