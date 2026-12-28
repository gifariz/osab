// The history case and buckling case forms: a modal history on a ground motion,
// its output grid taken from the records, the two warnings, damping by mode and a snapshot; a buckling case on a
// nonlinear case's end.

import { expect, test } from "@playwright/test";

import { fill, menu, openApp } from "./helpers";

const state = (page: import("@playwright/test").Page) => page.evaluate(() => window.__osab!.state().model);

test("history and buckling cases through the forms", async ({ page }) => {
  await openApp(page);
  await page.evaluate(
    (m) => window.__osab!.open(m, "history.json"),
    {
      materials: [],
      sections: [],
      frames: [],
      nodes: [{ id: "A", z: 3 }, { id: "B" }],
      supports: [{ node: "B", fix: "fixed" }],
      load_patterns: [{ id: "DEAD", type: "dead" }],
      load_cases: [{ id: "G", loads: [{ pattern: "DEAD", scale: 1 }], nonlinear: {} }],
      modal: { id: "Modal", modes: 3 },
      monitors: [{ id: "roof", joint: "A", dof: "UX" }],
      time_functions: [{ id: "H1", dt: 0.005, values: [0, 0.1, -0.2, 0.1, 0, 0.05, 0, 0, 0, 0, 0] }],
      ground_motions: [{ id: "GM1", h1: "H1", unit: 9.80665 }],
    },
  );
  const dlg = page.getByRole("dialog");
  await menu(page, "Define", "Load Cases");

  // A modal history on GM1 at 30 degrees.
  await dlg.getByRole("button", { name: "Add New…" }).click();
  await dlg.getByLabel("Case type", { exact: true }).selectOption("history");
  await fill(page, "Name", "TH1");
  await dlg.getByLabel("Angle of load 1", { exact: true }).fill("30");
  // The output grid: a coarse step warns; the records' grid clears both warnings.
  await fill(page, "Steps", "10");
  await fill(page, "Step", "0.01");
  await expect(dlg.getByText("The output step is longer than a record's step (0.005 s): peaks between the saved samples are missed.")).toBeVisible();
  await dlg.getByRole("button", { name: "The records' step and length" }).click();
  await expect(dlg.getByLabel("Step", { exact: true })).toHaveValue("0.005");
  await expect(dlg.getByLabel("Steps", { exact: true })).toHaveValue("10");
  await expect(dlg.locator(".warning")).toHaveCount(0);
  await fill(page, "Steps", "8");
  await expect(dlg.getByText("The case ends before its records do (at 0.05 s): it stops early.")).toBeVisible();
  await fill(page, "Steps", "400");
  // Damping: 3 % in every mode, mode 2 at 5 %; a snapshot at the roof's peak.
  await fill(page, "Ratio", "0.03");
  await dlg.getByLabel("Modes with their own ratio: a mode and its ratio per line", { exact: true }).fill("2 0.05");
  await dlg.getByLabel("At the peak of roof", { exact: true }).check();
  await dlg.getByRole("button", { name: "Add", exact: true }).click();
  expect((await state(page)).history_cases).toEqual([
    {
      id: "TH1",
      type: "modal",
      loads: [{ motion: "GM1", angle: 30 }],
      steps: { count: 400, dt: 0.005 },
      damping: { modal: { ratio: 0.03, overrides: [{ mode: 2, ratio: 0.05 }] } },
      output: { snapshots: { at_peak_of: ["roof"] } },
    },
  ]);

  // A buckling case on G's end.
  await dlg.getByRole("button", { name: "Add New…" }).click();
  await dlg.getByLabel("Case type", { exact: true }).selectOption("buckling");
  await fill(page, "Name", "BK");
  await fill(page, "Buckling modes", "4");
  await dlg.getByLabel("Stiffness", { exact: true }).selectOption("G");
  await dlg.getByRole("button", { name: "Add", exact: true }).click();
  expect((await state(page)).buckling_cases).toEqual([{ id: "BK", loads: [{ pattern: "DEAD", scale: 1 }], modes: 4, stiffness_from: "G" }]);
  await expect(dlg.getByLabel("Load cases", { exact: true }).locator("option")).toHaveText(["G", "Modal", "TH1", "BK"]);
  await dlg.getByRole("button", { name: "Close", exact: true }).click();
});
