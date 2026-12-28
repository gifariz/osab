// The browser's solver (WebAssembly in a worker): a long run can be stopped and the next run starts a
// new worker; a model above the browser's size limit stops with a message before the solve.

import { expect, test, type Page } from "@playwright/test";

import { chooseTables, menu, openApp } from "./helpers";

/** A 20 x 20 m slab on four corner supports, meshed n x n: (n + 1)^2 analysis joints. */
function slab(n: number) {
  const corners = [
    [0, 0],
    [20, 0],
    [20, 20],
    [0, 20],
  ];
  return {
    materials: [{ id: "C", E: 25e6, nu: 0.2 }],
    area_sections: [{ id: "S", type: "shell-thin", material: "C", thickness: 0.2 }],
    nodes: corners.map(([x, y], i) => ({ id: String(i + 1), x, y, z: 0 })),
    areas: [{ id: "F1", nodes: ["1", "2", "3", "4"], section: "S", mesh: { size: 20 / n } }],
    supports: ["1", "2", "3", "4"].map((node) => ({ node, fix: "fixed" })),
    load_cases: [{ id: "Q", area_loads: [{ area: "F1", dir: "Z", q: -10 }] }],
  };
}

async function open(page: Page, model: unknown) {
  await page.evaluate((m) => window.__osab!.open(m, "slab.json"), model);
}

test("a long run can be stopped, and the next run works", async ({ page }) => {
  await openApp(page);
  await open(page, slab(85));
  await page.keyboard.press("F5");
  // The Stop button shows once a run takes longer than half a second.
  const stop = page.getByRole("button", { name: "Running… · Stop" });
  await stop.click();
  await expect(page.getByRole("status")).toContainText("Analysis stopped.");
  await expect(stop).toBeHidden();
  expect(await page.evaluate(() => window.__osab!.state().results)).toBeNull();

  await page.keyboard.press("F5");
  await expect(page.getByRole("status")).toContainText("Analysis complete. Equilibrium check passed.", { timeout: 120_000 });
  expect(await page.evaluate(() => window.__osab!.state().results!.mesh!.joints.length)).toBe(86 * 86 - 4);
});

test("a model above the size limit stops before the solve", async ({ page }) => {
  await openApp(page);
  await open(page, slab(150));
  await page.keyboard.press("F5");
  await expect(page.getByRole("status")).toContainText(
    /This model has 22801 analysis joints; the browser version solves up to \d+\. Use the desktop app for bigger models\./,
  );
  expect(await page.evaluate(() => window.__osab!.state().running)).toBe(false);
});

test("deleting a case removes it from acceptance in the browser worker", async ({ page }) => {
  const model = {
    version: 5,
    units: { force: "kN", length: "m" },
    materials: [{ id: "S", E: 200_000_000, nu: 0.3, weight: 78.5 }],
    sections: [{ id: "R", A: 0.05, I22: 0.0001, I33: 0.0001, J: 0.0001 }],
    nodes: [
      { id: "1", x: 0, y: 0, z: 0 },
      { id: "2", x: 0, y: 0, z: 3 },
    ],
    hinge_properties: [
      {
        id: "H1",
        type: "moment-rotation",
        direction: "M3",
        relative: { moment: false, rotation: false },
        points: [
          [0.0, 20.0],
          [0.02, 25.0],
        ],
        beyond_last: "extrapolate",
        hysteresis: "kinematic",
        limits: { IO: 0.002 },
      },
    ],
    frames: [{ id: "C1", type: "frame", nodes: ["1", "2"], material: "S", section: "R", hinges: [{ at: 0.0, property: "H1" }] }],
    supports: [
      { node: "1", fix: "fixed" },
      { node: "2", fix: ["uy", "uz", "rx", "rz"] },
    ],
    load_patterns: [{ id: "LAT", type: "other", node_loads: [{ node: "2", fx: 20 }], frame_loads: [], self_weight: 0 }],
    load_cases: [
      { id: "NL1", nonlinear: true, loads: [{ pattern: "LAT", scale: 1 }], steps: 5 },
      { id: "NL2", nonlinear: true, loads: [{ pattern: "LAT", scale: 1.2 }], steps: 5 },
    ],
    limit_states: [{ id: "IO" }],
  };

  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "browser-delete-acc.json"), model);
  await page.keyboard.press("F5");
  await expect(page.getByLabel("Results load case").locator('option[value^="NL2"]').first()).toBeAttached({ timeout: 60_000 });

  await menu(page, "Display", "Tables");
  await chooseTables(page, ["Acceptance Ratios"]);
  await expect(page.getByTestId("table-acceptance-components").locator("tbody tr").first()).toBeVisible();
  const beforeCases = await page.evaluate(() => window.__osab!.state().acceptance?.cases.map((c) => c.case) ?? []);
  expect(beforeCases).toContain("NL1");
  expect(beforeCases).toContain("NL2");
  await page.getByRole("dialog", { name: "Tables", exact: true }).getByRole("button", { name: "Close", exact: true }).click();

  // Delete NL1's results via Analyze > Load Cases to Run.
  await menu(page, "Analyze", "Load Cases to Run");
  const runDlg = page.getByRole("dialog", { name: "Load Cases to Run" });
  await runDlg.locator("tbody tr", { hasText: "NL1" }).click();
  await runDlg.getByRole("button", { name: "Delete Results of Selected" }).click();
  await runDlg.getByRole("button", { name: "OK", exact: true }).click();

  // Reopen Acceptance Ratios: NL1 must no longer appear in acceptance.cases, while NL2 remains.
  await menu(page, "Display", "Tables");
  await chooseTables(page, ["Acceptance Ratios"]);
  await expect(page.getByTestId("table-acceptance-components").locator("tbody tr").first()).toBeVisible();
  const afterCases = await page.evaluate(() => window.__osab!.state().acceptance?.cases.map((c) => c.case) ?? []);
  expect(afterCases).not.toContain("NL1");
  expect(afterCases).toContain("NL2");
});

test("after the browser worker reloads while the page still holds results, both acceptance and tables say run again", async ({ page }) => {
  const model = {
    version: 5,
    dimension: "3D",
    units: { force: "kN", length: "m" },
    materials: [{ id: "S", E: 200_000_000, nu: 0.3, weight: 78.5 }],
    sections: [{ id: "R", A: 0.05, I22: 0.0001, I33: 0.0001, J: 0.0001 }],
    nodes: [
      { id: "1", x: 0, y: 0, z: 0 },
      { id: "2", x: 0, y: 0, z: 3 },
    ],
    hinge_properties: [
      {
        id: "H1",
        type: "moment-rotation",
        direction: "M3",
        relative: { moment: false, rotation: false },
        points: [
          [0.0, 20.0],
          [0.02, 25.0],
        ],
        beyond_last: "extrapolate",
        hysteresis: "kinematic",
        limits: { IO: 0.002 },
      },
    ],
    frames: [{ id: "C1", type: "frame", nodes: ["1", "2"], material: "S", section: "R", hinges: [{ at: 0.0, property: "H1" }] }],
    supports: [
      { node: "1", fix: "fixed" },
      { node: "2", fix: ["uy", "uz", "rx", "rz"] },
    ],
    load_patterns: [{ id: "DEAD", type: "dead", node_loads: [], frame_loads: [], self_weight: 1 }],
    load_cases: [{ id: "DEAD", loads: [{ pattern: "DEAD", scale: 1 }] }],
    time_functions: [{ id: "TF", points: [[0.0, 0.0], [0.05, 50.0], [0.1, 50.0], [0.15, 0.0]] }],
    ground_motions: [{ id: "GM1", h1: "TF", unit: 1.0, scale: 1.0 }],
    history_cases: [
      {
        id: "TH1",
        type: "direct",
        nonlinear: true,
        loads: [{ motion: "GM1" }],
        steps: { count: 10, dt: 0.01 },
      },
    ],
    limit_states: [{ id: "IO" }],
  };

  await openApp(page);
  await page.evaluate((m) => window.__osab!.open(m, "browser-reload-acc.json"), model);
  await page.keyboard.press("F5");
  await expect(page.getByLabel("Results load case").locator('option[value^="TH1"]').first()).toBeAttached({ timeout: 60_000 });

  // Terminate the worker while the page still holds results; the next call spawns a fresh worker with no stored run.
  await page.evaluate(() => window.__osab!.stopWorker());
  expect(await page.evaluate(() => window.__osab!.state().results !== null)).toBe(true);

  // Acceptance Ratios fails cleanly and tells the user to run the analysis again.
  await menu(page, "Display", "Tables");
  await chooseTables(page, ["Acceptance Ratios"]);
  await expect(page.getByRole("status")).toContainText("Run the analysis again (F5).");
  await expect(page.getByRole("dialog", { name: "Tables", exact: true })).toContainText("Run the analysis again (F5).");
  await expect(page.getByTestId("table-acceptance-components")).toHaveCount(0);
  await page.getByRole("dialog", { name: "Tables", exact: true }).getByRole("button", { name: "Close", exact: true }).click();

  // A table whose values were not yet fetched to the page (Frame Forces) also says to run the analysis again.
  await menu(page, "Display", "Tables");
  await chooseTables(page, ["Frame Forces"]);
  await expect(page.getByRole("status")).toContainText("Run the analysis again (F5).");
  await expect(page.getByTestId("table-forces")).toHaveCount(0);
});
