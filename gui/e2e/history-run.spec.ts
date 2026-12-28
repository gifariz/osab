// A real modal history in the app: a two-mass frame under a ground acceleration with a
// roof monitor and a snapshot at its peak; after the run the picker lists its kept steps with their times and its
// maximum and minimum, and Display > Histories draws the roof against time, its cursor moving over every row and the
// views following only to a kept step.

import { expect, test } from "@playwright/test";

import { menu, openApp } from "./helpers";

test("a modal history's kept steps and its histories", async ({ page }) => {
  await openApp(page);
  const values = Array.from({ length: 60 }, (_, i) => Math.sin(i * 0.3) * 0.2);
  await page.evaluate(
    (m) => window.__osab!.open(m, "history-run.json"),
    {
      materials: [{ id: "S", E: 200e6, nu: 0.3 }],
      sections: [{ id: "R", A: 0.01, I22: 1e-4, I33: 1e-4, J: 1e-4 }],
      nodes: [{ id: "1" }, { id: "2", z: 3 }, { id: "3", x: 4, z: 3 }, { id: "4", x: 4 }],
      frames: [
        { id: "C1", type: "frame", nodes: ["1", "2"], material: "S", section: "R" },
        { id: "B1", type: "frame", nodes: ["2", "3"], material: "S", section: "R" },
        { id: "C2", type: "frame", nodes: ["4", "3"], material: "S", section: "R" },
      ],
      supports: [{ node: "1", fix: "fixed" }, { node: "4", fix: "fixed" }],
      masses: [{ node: "2", ux: 5, uy: 5 }, { node: "3", ux: 5, uy: 5 }],
      load_patterns: [{ id: "DEAD", type: "dead" }],
      load_cases: [{ id: "DEAD", loads: [{ pattern: "DEAD", scale: 1 }] }],
      modal: { id: "Modal", modes: 3 },
      monitors: [{ id: "roof", joint: "3", dof: "UX" }, { id: "shear", base: "FX" }],
      time_functions: [{ id: "H", dt: 0.01, values }],
      history_cases: [{ id: "TH", type: "modal", loads: [{ dir: "X", function: "H", scale: 9.80665 }], steps: { count: 50, dt: 0.01 }, output: { snapshots: { at_peak_of: ["roof"], times: [0.1] } } }],
    },
  );
  await page.keyboard.press("F5");
  const picker = page.getByLabel("Results load case");
  await expect(picker.locator("option")).toHaveText(["TH", "DEAD"], { timeout: 60_000 });
  const th = await page.evaluate(() => window.__osab!.state().results!.cases.filter((c) => c.id === "TH").map((c) => [c.step, c.steps?.count, c.steps?.coordinate]));
  // The kept steps (at 0.1 s and at the roof's peak) and the maximum and minimum, each knowing the case's 51 rows.
  expect(th.filter(([s]) => typeof s === "number").length).toBeGreaterThanOrEqual(1);
  expect(th.map(([s]) => s)).toContain("max");
  expect(th.every(([, n, c]) => n === 51 && c === "time")).toBe(true);

  await picker.selectOption("TH");
  await page.getByLabel("Value", { exact: true }).selectOption("step");
  await expect(page.locator(".step-at")).toContainText("time ");
  // The time slider: row 0 (t = 0) keeps no values; the browser shows the kept steps only, and says so.
  const slider = page.getByLabel("Time", { exact: true });
  await expect(slider).toHaveAttribute("max", "50");
  await slider.fill("0");
  await expect(page.getByText("This step keeps no values: in the browser only the kept steps are shown")).toBeVisible();

  await menu(page, "Display", "Histories");
  const dlg = page.getByRole("dialog");
  const plot = dlg.getByRole("img", { name: "Histories" });
  await expect(plot.locator("path.curve")).toHaveCount(1);
  await expect(dlg).toContainText("Time (s)");
  await expect(dlg).toContainText("roof: 3 UX (mm)");
  // Home: row 0 (t = 0) keeps no values: the window says the views stay where they are.
  await plot.focus();
  await page.keyboard.press("Home");
  await expect(dlg.locator(".plot-readout")).toHaveText(/^0, /);
  await expect(dlg).toContainText("Step 0 keeps no values (only its histories)");
  await dlg.getByRole("button", { name: "Close", exact: true }).click();
});

test("a mean of two records' histories runs and shows as a maximum and a minimum", async ({ page }) => {
  await openApp(page);
  const wave = (f: number) => Array.from({ length: 60 }, (_, i) => Math.sin(i * f) * 0.2);
  await page.evaluate(
    (m) => window.__osab!.open(m, "mean-run.json"),
    {
      materials: [{ id: "S", E: 200e6, nu: 0.3 }],
      sections: [{ id: "R", A: 0.01, I22: 1e-4, I33: 1e-4, J: 1e-4 }],
      nodes: [{ id: "1" }, { id: "2", z: 3 }, { id: "3", x: 4, z: 3 }, { id: "4", x: 4 }],
      frames: [
        { id: "C1", type: "frame", nodes: ["1", "2"], material: "S", section: "R" },
        { id: "B1", type: "frame", nodes: ["2", "3"], material: "S", section: "R" },
        { id: "C2", type: "frame", nodes: ["4", "3"], material: "S", section: "R" },
      ],
      supports: [{ node: "1", fix: "fixed" }, { node: "4", fix: "fixed" }],
      masses: [{ node: "2", ux: 5, uy: 5 }, { node: "3", ux: 5, uy: 5 }],
      load_patterns: [{ id: "DEAD", type: "dead" }],
      load_cases: [{ id: "DEAD", loads: [{ pattern: "DEAD", scale: 1 }] }],
      modal: { id: "Modal", modes: 3 },
      time_functions: [{ id: "H1", dt: 0.01, values: wave(0.3) }, { id: "H2", dt: 0.01, values: wave(0.5) }],
      history_cases: [1, 2].map((n) => ({ id: `TH${n}`, type: "modal", loads: [{ dir: "X", function: `H${n}`, scale: 9.80665 }], steps: { count: 50, dt: 0.01 } })),
      load_combinations: [{ id: "MEAN", type: "mean", of: "peaks", items: [{ case: "TH1", scale: 1 }, { case: "TH2", scale: 1 }] }],
    },
  );
  await page.keyboard.press("F5");
  const picker = page.getByLabel("Results load case");
  await expect(picker.locator("option")).toContainText(["MEAN"], { timeout: 60_000 });
  const mean = await page.evaluate(() => window.__osab!.state().results!.cases.filter((c) => c.id === "MEAN").map((c) => [c.step, c.combination]));
  expect(mean).toEqual([["max", "mean"], ["min", "mean"]]);
  await picker.selectOption("MEAN");
  await expect(page.getByLabel("Value", { exact: true }).locator("option")).toHaveText(["Max", "Min"]);
});
