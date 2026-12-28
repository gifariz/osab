// Direct history continuing a history and the record's first value:
// Cantilever column under joint load pattern HX * KTWO:
// WHOLE (100 steps) vs PART1 (40 steps) + PART2 (created in the form, continuing PART1, 60 steps, arrival -0.4).
// Balanced (default, omitted from saved file) matches WHOLE within 1e-8 relative;
// Applied (saved as first_value: "applied") differs from WHOLE.
// Both runs emit the solver's Analysis Messages note with each choice's wording.

import fs from "node:fs";

import { expect, test } from "@playwright/test";

import { fill, menu, openApp } from "./helpers";

function columnModel() {
  const E = 25e6;
  const L = 4.0;
  const I = 0.2 ** 4 / 12;
  const shear = L / ((E / 2.4) * (1 / 620.5321683876093 - L ** 3 / (12 * E * I)));
  return {
    version: 5,
    units: { force: "kN", length: "m" },
    materials: [{ id: "C", E, nu: 0.2, weight: 0.0 }],
    sections: [{ id: "S", A: 0.04, I22: I, I33: I, As2: shear, As3: shear, J: 0.0001 }],
    nodes: [
      { id: "base", x: 0, y: 0, z: 0 },
      { id: "roof", x: 0, y: 0, z: 4 },
    ],
    frames: [{ id: "col", type: "frame", nodes: ["base", "roof"], material: "C", section: "S" }],
    supports: [
      { node: "base", fix: "fixed" },
      { node: "roof", fix: ["uz", "rx", "ry", "rz"] },
    ],
    masses: [{ node: "roof", ux: 20.0, uy: 20.0 }],
    mass_source: { elements: false, joint_masses: true, lateral_only: true, lump_at_stories: false },
    load_patterns: [{ id: "HX", type: "other", node_loads: [{ node: "roof", fx: 10.0 }] }],
    load_cases: [{ id: "STATIC", loads: [{ pattern: "HX", scale: 1 }] }],
    time_functions: [
      {
        id: "KTWO",
        points: [
          [0.0, -0.4],
          [0.2, 0.8],
          [0.5, 0.1],
          [1.0, 0.3],
        ],
      },
    ],
    monitors: [{ id: "ux", joint: "roof", dof: "UX" }],
    history_cases: [
      {
        id: "WHOLE",
        type: "direct",
        nonlinear: true,
        loads: [{ pattern: "HX", function: "KTWO" }],
        steps: { count: 100, dt: 0.01 },
        tolerance: 1e-10,
        output: { snapshots: { times: [1.0] } },
      },
      {
        id: "PART1",
        type: "direct",
        nonlinear: true,
        loads: [{ pattern: "HX", function: "KTWO" }],
        steps: { count: 40, dt: 0.01 },
        tolerance: 1e-10,
      },
    ],
  };
}

async function lastRoofUx(page: import("@playwright/test").Page, caseId: string, step: number): Promise<number> {
  const val = await page.evaluate(
    async ({ id, st }) => {
      // Every case's values: the app itself loads only those of the case it shows.
      const r = await window.__osab!.allResults({ kinds: ["primary"], shapes: false });
      const c = r?.cases.find((x) => x.id === id && x.step === st);
      const disp = c?.displacements?.find((d) => d.node === "roof");
      return disp ? disp.ux : null;
    },
    { id: caseId, st: step },
  );
  expect(val, `${caseId} step ${step} roof UX`).not.toBeNull();
  return val!;
}

test("history continuing a history: balanced matches whole record, applied differs, notes and saved file match", async ({ page }) => {
  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "first-value.osab"), columnModel());

  // Create PART2 in the form continuing PART1 (60 steps of 0.01 s, arrival -0.4, tolerance 1e-10, Balanced).
  await menu(page, "Define", "Load Cases");
  const dlg = page.getByRole("dialog");
  await dlg.getByRole("button", { name: "Add New…" }).click();
  await dlg.getByLabel("Case type", { exact: true }).selectOption("direct");

  await fill(page, "Name", "PART2");
  await dlg.getByRole("checkbox", { name: "Nonlinear (laws with memory, hinges, fibers)", exact: true }).check();
  await dlg.getByLabel("Start from", { exact: true }).selectOption("PART1");

  // P-Delta checkbox is replaced by the single line referencing PART1; first_value control appears with hint.
  await expect(dlg).toContainText("P-Delta: as in PART1, which it continues.");
  await expect(dlg.getByRole("checkbox", { name: /P-Delta/ })).toHaveCount(0);
  const firstValSel = dlg.getByLabel("The record's first value", { exact: true });
  await expect(firstValSel).toHaveValue("balanced");
  await expect(dlg).toContainText("For a record that does not start at zero.");

  // Load 1: Load pattern HX * KTWO, arrival -0.4.
  await dlg.getByLabel("Load 1", { exact: true }).selectOption("pattern");
  await dlg.getByLabel("Load pattern of load 1", { exact: true }).selectOption("HX");
  await dlg.getByLabel("Time function of load 1", { exact: true }).selectOption("KTWO");
  await fill(page, "Arrival of load 1", "-0.4");

  await fill(page, "Steps", "60");
  await fill(page, "Step", "0.01");
  await fill(page, "Tolerance", "1e-10");
  await fill(page, "At the times (s)", "0.6");

  await dlg.getByRole("button", { name: "Add", exact: true }).click();
  await dlg.getByRole("button", { name: "Close", exact: true }).click();

  // Save file: Balanced is omitted from PART2.
  const [dl1] = await Promise.all([page.waitForEvent("download"), page.keyboard.press("Control+s")]);
  const saved1 = JSON.parse(fs.readFileSync((await dl1.path())!, "utf8"));
  const p2Saved1 = saved1.history_cases.find((c: { id: string }) => c.id === "PART2");
  expect(p2Saved1.continue_from).toBe("PART1");
  expect("first_value" in p2Saved1).toBe(false);
  expect("geometry" in p2Saved1).toBe(false);

  // Run analysis (F5) and wait for PART2 results.
  await page.keyboard.press("F5");
  const picker = page.getByLabel("Results load case");
  await expect(picker.locator("option")).toHaveText(["WHOLE", "PART1", "STATIC", "PART2"], { timeout: 60_000 });

  const uWhole = await lastRoofUx(page, "WHOLE", 100);
  const uBal = await lastRoofUx(page, "PART2", 60);
  expect(Math.abs(uWhole)).toBeGreaterThan(1e-6);
  expect(Math.abs(uBal - uWhole) / Math.abs(uWhole)).toBeLessThan(1e-8);

  // Check Analysis Messages note for Balanced.
  await menu(page, "Analyze", "Analysis Messages");
  const msgDlg1 = page.getByRole("dialog", { name: "Analysis Messages" });
  await expect(msgDlg1).toContainText("history case PART2: its functions do not start at zero");
  await expect(msgDlg1).toContainText("These first values are taken as balanced at its start: only the change from them acts");
  await msgDlg1.getByRole("button", { name: "Close", exact: true }).click();

  // Switch PART2 to "Applied as written" in the form.
  await menu(page, "Define", "Load Cases");
  const dlg2 = page.getByRole("dialog");
  await dlg2.getByLabel("Load cases", { exact: true }).selectOption("PART2");
  await dlg2.getByLabel("The record's first value", { exact: true }).selectOption("applied");
  await dlg2.getByRole("button", { name: "Apply", exact: true }).click();
  await dlg2.getByRole("button", { name: "Close", exact: true }).click();

  // Save file: Applied is written as first_value: "applied".
  const [dl2] = await Promise.all([page.waitForEvent("download"), page.keyboard.press("Control+s")]);
  const saved2 = JSON.parse(fs.readFileSync((await dl2.path())!, "utf8"));
  const p2Saved2 = saved2.history_cases.find((c: { id: string }) => c.id === "PART2");
  expect(p2Saved2.first_value).toBe("applied");

  // Re-run analysis (F5): results cleared on edit, wait for PART2 again.
  await page.keyboard.press("F5");
  await expect(picker.locator("option")).toHaveText(["WHOLE", "PART1", "STATIC", "PART2"], { timeout: 60_000 });

  const uApp = await lastRoofUx(page, "PART2", 60);
  expect(Math.abs(uApp - uWhole) / Math.abs(uWhole)).toBeGreaterThan(1e-3);

  // Check Analysis Messages note for Applied.
  await menu(page, "Analyze", "Analysis Messages");
  const msgDlg2 = page.getByRole("dialog", { name: "Analysis Messages" });
  await expect(msgDlg2).toContainText("history case PART2: its functions do not start at zero");
  await expect(msgDlg2).toContainText('These first values are applied from its start, as written (first_value "applied")');
  await msgDlg2.getByRole("button", { name: "Close", exact: true }).click();
});
